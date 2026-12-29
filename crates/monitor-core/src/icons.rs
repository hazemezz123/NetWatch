//! Windows executable icon extraction, PNG encoding, and lazy caching.

use std::collections::HashMap;
use std::path::Path;

/// Extract the large shell icon of an executable and encode it as PNG bytes.
///
/// Returns `None` for fallback keys such as `"System"` or `"Unknown (PID 1234)"`,
/// for paths that are not existing files, and for any failure during icon
/// extraction or PNG encoding. This function never panics.
pub fn extract_icon_png(exe_path: &str) -> Option<Vec<u8>> {
    let trimmed = exe_path.trim().trim_matches('"');
    if trimmed.is_empty() || is_fallback_key(trimmed) {
        return None;
    }
    if !Path::new(trimmed).is_file() {
        return None;
    }

    #[cfg(windows)]
    {
        extract_icon_png_windows(trimmed)
    }
    #[cfg(not(windows))]
    {
        let _ = trimmed;
        None
    }
}

fn is_fallback_key(value: &str) -> bool {
    value.eq_ignore_ascii_case("system") || value.to_ascii_lowercase().starts_with("unknown (pid ")
}

/// Encode tightly packed RGBA8 pixels as a PNG image.
fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
        writer.finish().ok()?;
    }
    Some(out)
}

/// In-memory cache of extracted PNG icons keyed by `exe_key`.
///
/// Negative results are cached too, so a failed extraction is only attempted
/// once per key per monitor session (the database keeps `icon_png` NULL and a
/// later session may retry).
#[derive(Default)]
pub(crate) struct IconCache {
    entries: HashMap<String, Option<Vec<u8>>>,
}

impl IconCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Return the cached PNG for `exe_key`, extracting it from `exe_path` on first use.
    pub(crate) fn get_or_extract(&mut self, exe_key: &str, exe_path: &str) -> Option<&[u8]> {
        self.entries
            .entry(exe_key.to_string())
            .or_insert_with(|| extract_icon_png(exe_path))
            .as_deref()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

// The shell icon lookup (`SHGetFileInfoW`) intermittently returns a null icon
// handle when called concurrently from several threads in the same process, so
// serialise the shell/GDI extraction. Icon extraction happens at most once per
// app, making the lock effectively free.
#[cfg(windows)]
static ICON_EXTRACTION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(windows)]
fn extract_icon_png_windows(exe_path: &str) -> Option<Vec<u8>> {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    };
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    /// Owns an `HICON` returned by `SHGetFileInfoW` and always destroys it on drop.
    struct IconGuard(HICON);
    impl Drop for IconGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    DestroyIcon(self.0);
                }
            }
        }
    }

    /// Owns a GDI bitmap (`hbmColor` or `hbmMask`) and always deletes it on drop.
    struct BitmapGuard(HBITMAP);
    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    DeleteObject(self.0 as HGDIOBJ);
                }
            }
        }
    }

    /// Owns a device context from `GetDC` and always releases it on drop.
    struct DcGuard(HDC);
    impl Drop for DcGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    ReleaseDC(std::ptr::null_mut(), self.0);
                }
            }
        }
    }

    // Shell icons are small; reject absurd dimensions from a corrupt bitmap.
    const MAX_ICON_DIMENSION: u32 = 1024;

    let _serial = ICON_EXTRACTION_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let wide_path: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file_info: SHFILEINFOW = unsafe { zeroed() };
    let found = unsafe {
        SHGetFileInfoW(
            wide_path.as_ptr(),
            0,
            &mut file_info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if found == 0 || file_info.hIcon.is_null() {
        return None;
    }
    let icon = IconGuard(file_info.hIcon);

    let mut icon_info: ICONINFO = unsafe { zeroed() };
    if unsafe { GetIconInfo(icon.0, &mut icon_info) } == 0 {
        return None;
    }
    // Take ownership of both bitmaps immediately so no early return below can leak them.
    let _mask = BitmapGuard(icon_info.hbmMask);
    let color = BitmapGuard(icon_info.hbmColor);
    if color.0.is_null() {
        // Monochrome icons have no color bitmap; skip rather than emit a black square.
        return None;
    }

    let mut bitmap: BITMAP = unsafe { zeroed() };
    let got = unsafe {
        GetObjectW(
            color.0 as HGDIOBJ,
            size_of::<BITMAP>() as i32,
            (&mut bitmap as *mut BITMAP).cast::<c_void>(),
        )
    };
    if got == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
        return None;
    }
    let width = bitmap.bmWidth as u32;
    let height = bitmap.bmHeight as u32;
    if width > MAX_ICON_DIMENSION || height > MAX_ICON_DIMENSION {
        return None;
    }

    let dc_raw = unsafe { GetDC(std::ptr::null_mut()) };
    if dc_raw.is_null() {
        return None;
    }
    let dc = DcGuard(dc_raw);

    let mut bmi: BITMAPINFO = unsafe { zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // negative height requests top-down scanlines
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let mut pixels = vec![0u8; pixel_count.checked_mul(4)?];
    let lines = unsafe {
        GetDIBits(
            dc.0,
            color.0,
            0,
            height,
            pixels.as_mut_ptr().cast::<c_void>(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines <= 0 || lines as u32 != height {
        return None;
    }

    // GetDIBits yields BGRA; PNG expects RGBA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    // Legacy icons without an alpha channel come back fully transparent; make
    // them opaque so the extracted icon is not invisible.
    if pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
    }

    encode_rgba_png(&pixels, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notepad_path() -> String {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        format!(r"{root}\System32\notepad.exe")
    }

    #[test]
    fn extracts_png_icon_from_known_windows_binary() {
        let path = notepad_path();
        assert!(Path::new(&path).is_file(), "expected {path} to exist");
        let png = extract_icon_png(&path).expect("icon for notepad.exe");
        assert!(png.len() > 24, "unexpected icon size {}", png.len());
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

        // PNG IHDR stores width/height as big-endian u32 at bytes 16..24.
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert!(
            width >= 16 && height >= 16,
            "unexpected icon dimensions {width}x{height}"
        );
    }

    #[test]
    fn concurrent_extractions_all_succeed() {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    let path = notepad_path();
                    (0..5).all(|_| {
                        extract_icon_png(&path)
                            .is_some_and(|png| png.starts_with(b"\x89PNG\r\n\x1a\n"))
                    })
                })
            })
            .collect();
        for handle in handles {
            assert!(
                handle.join().expect("worker thread"),
                "icon extraction failed"
            );
        }
    }

    #[test]
    fn nonexistent_path_returns_none() {
        assert!(extract_icon_png(r"C:\definitely\not\here\missing.exe").is_none());
    }

    #[test]
    fn fallback_labels_empty_strings_and_directories_return_none() {
        for key in [
            "",
            "   ",
            "System",
            "system",
            "Unknown (PID 0)",
            "Unknown (PID 1234)",
            "unknown (pid 4)",
        ] {
            assert!(extract_icon_png(key).is_none(), "expected None for {key:?}");
        }

        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        assert!(
            extract_icon_png(&root).is_none(),
            "directories must not be treated as executables"
        );
    }

    #[test]
    fn encodes_rgba_pixels_as_png() {
        let rgba = [
            255u8, 0, 0, 255, // red
            0, 255, 0, 255, // green
            0, 0, 255, 255, // blue
            255, 255, 255, 0, // transparent white
        ];
        let png = encode_rgba_png(&rgba, 2, 2).expect("valid png");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(png[12..16], *b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 2);

        assert!(encode_rgba_png(&rgba[..8], 2, 2).is_none());
        assert!(encode_rgba_png(&[], 0, 0).is_none());
    }

    #[test]
    fn icon_cache_remembers_successes_and_failures_per_key() {
        let mut cache = IconCache::new();

        let missing_key = r"c:\definitely\missing\app.exe";
        assert!(cache.get_or_extract(missing_key, missing_key).is_none());
        assert_eq!(cache.len(), 1);
        assert!(cache.get_or_extract(missing_key, missing_key).is_none());
        assert_eq!(cache.len(), 1);

        let path = notepad_path();
        let first = cache
            .get_or_extract(&path, &path)
            .expect("notepad icon")
            .to_vec();
        let second = cache
            .get_or_extract(&path, &path)
            .expect("notepad icon")
            .to_vec();
        assert_eq!(first, second);
        assert_eq!(&first[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(cache.len(), 2);
    }
}

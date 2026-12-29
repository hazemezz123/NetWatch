fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");

    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let icon = manifest_dir.join("icons").join("icon.ico");

    // tauri-winres canonicalizes the app icon path and escapes apostrophes in it
    // with a backslash, which rc.exe treats as a literal path character and
    // cannot find. When the workspace path contains an apostrophe, stage a copy
    // of the icon in the temp directory (whose path has none) and point
    // tauri-build at that copy just for the duration of resource compilation.
    // On CI runners without an apostrophe in the path, use the icon directly.
    let mut staged: Option<std::path::PathBuf> = None;
    let icon_path = if icon.to_string_lossy().contains('\'') {
        let temp =
            std::env::temp_dir().join(format!("netwatch-ui-icon-{}.ico", std::process::id()));
        std::fs::copy(&icon, &temp).expect("stage icon.ico for Windows resource compilation");
        staged = Some(temp.clone());
        temp
    } else {
        icon
    };

    let result = tauri_build::try_build(
        tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new().window_icon_path(&icon_path)),
    );
    if let Some(path) = staged {
        let _ = std::fs::remove_file(path);
    }
    result.expect("failed to run tauri-build");
}

//! Tray tooltip and menu-shape helpers.

use tauri::Runtime;
use tauri::tray::TrayIcon;

pub(crate) const TRAY_ID: &str = "netwatch-tray";
pub(crate) const TRAY_OPEN_ID: &str = "open";
pub(crate) const TRAY_ELEVATE_ID: &str = "restart-admin";
pub(crate) const TRAY_QUIT_ID: &str = "quit";

/// Format a bytes-per-second rate compactly for the tray tooltip.
///
/// Examples: `0 B/s`, `84 KB/s`, `1.42 MB/s`, `12.5 MB/s`.
pub(crate) fn format_rate(bps: f64) -> String {
    const UNITS: [&str; 5] = ["KB/s", "MB/s", "GB/s", "TB/s", "PB/s"];
    if !bps.is_finite() || bps <= 0.0 {
        return "0 B/s".to_string();
    }
    if bps < 1024.0 {
        return format!("{} B/s", bps.round() as u64);
    }

    let mut scaled = bps / 1024.0;
    let mut unit = 0usize;
    while scaled >= 1024.0 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
    }

    // Keep the tooltip short: whole units from 10 up (matching "84 KB/s"),
    // two decimals below 10 (matching "1.42 MB/s").
    let mut decimals = if scaled >= 10.0 { 0 } else { 2 };
    let mut rounded = round_to(scaled, decimals);
    if rounded >= 1024.0 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
        decimals = if scaled >= 10.0 { 0 } else { 2 };
        rounded = round_to(scaled, decimals);
    }
    format!("{rounded:.decimals$} {}", UNITS[unit])
}

fn round_to(value: f64, decimals: usize) -> f64 {
    let factor = 10f64.powi(decimals as i32);
    (value * factor).round() / factor
}

/// Tooltip shown on hover over the tray icon.
pub(crate) fn tray_tooltip(is_live: bool, rx_bps: f64, tx_bps: f64) -> String {
    if is_live {
        format!(
            "NetWatch — ↓ {}  ↑ {}",
            format_rate(rx_bps.max(0.0)),
            format_rate(tx_bps.max(0.0))
        )
    } else {
        "NetWatch (History Only)".to_string()
    }
}

/// Whether the tray menu should offer "Restart as Administrator".
///
/// Only useful when live capture is not running and the process is not
/// already elevated.
pub(crate) fn tray_shows_elevate(is_live: bool, is_admin: bool) -> bool {
    !is_live && !is_admin
}

/// Refresh the tray icon tooltip from the latest aggregate speeds.
pub(crate) fn update_tooltip<R: Runtime>(
    tray: &TrayIcon<R>,
    is_live: bool,
    rx_bps: f64,
    tx_bps: f64,
) {
    let _ = tray.set_tooltip(Some(tray_tooltip(is_live, rx_bps, tx_bps)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_rate_handles_zero_bytes_and_kilobytes() {
        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(-5.0), "0 B/s");
        assert_eq!(format_rate(f64::NAN), "0 B/s");
        assert_eq!(format_rate(f64::INFINITY), "0 B/s");
        assert_eq!(format_rate(1.0), "1 B/s");
        assert_eq!(format_rate(512.6), "513 B/s");
        assert_eq!(format_rate(1023.4), "1023 B/s");
        assert_eq!(format_rate(1024.0), "1.00 KB/s");
        assert_eq!(format_rate(1024.0 * 9.5), "9.50 KB/s");
        assert_eq!(format_rate(84.0 * 1024.0), "84 KB/s");
    }

    #[test]
    fn format_rate_scales_through_megabytes_and_beyond() {
        assert_eq!(format_rate(1.42 * 1024.0 * 1024.0), "1.42 MB/s");
        assert_eq!(format_rate(12.5 * 1024.0 * 1024.0), "13 MB/s");
        assert_eq!(format_rate(1024f64.powi(3)), "1.00 GB/s");
        assert_eq!(format_rate(250.0 * 1024f64.powi(3)), "250 GB/s");
        assert_eq!(format_rate(1024f64.powi(4) * 3.25), "3.25 TB/s");
        assert_eq!(format_rate(1024f64.powi(5) * 2.0), "2.00 PB/s");
    }

    #[test]
    fn format_rate_promotes_when_rounding_reaches_1024() {
        // 1023.6 KB rounds to 1024 KB at zero decimals -> should become 1.00 MB/s.
        assert_eq!(format_rate(1023.6 * 1024.0), "1.00 MB/s");
        // Below ten, two decimals could still round up to 1024.00.
        assert_eq!(format_rate(1023.999 * 1024.0), "1.00 MB/s");
    }

    #[test]
    fn tray_tooltip_matches_live_example_and_history_only_text() {
        assert_eq!(
            tray_tooltip(true, 1.42 * 1024.0 * 1024.0, 84.0 * 1024.0),
            "NetWatch — ↓ 1.42 MB/s  ↑ 84 KB/s"
        );
        assert_eq!(tray_tooltip(true, 0.0, 0.0), "NetWatch — ↓ 0 B/s  ↑ 0 B/s");
        assert_eq!(tray_tooltip(false, 123.0, 456.0), "NetWatch (History Only)");
    }

    #[test]
    fn elevate_item_is_only_listed_when_not_live_and_not_admin() {
        assert!(tray_shows_elevate(false, false));
        assert!(!tray_shows_elevate(true, true));
        assert!(!tray_shows_elevate(false, true));
        assert!(!tray_shows_elevate(true, false));
    }
}

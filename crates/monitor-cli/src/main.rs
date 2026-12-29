use anyhow::{Result, bail};
use monitor_core::{AppTrafficSnapshot, AppUsageRecord, HistoryStore, NetworkMonitor, TimeRange};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
const SLEEP_SLICE: Duration = Duration::from_millis(50);
const TOP_APPS: usize = 15;
const NAME_WIDTH: usize = 28;
const ICON_WIDTH: usize = 6;
const COL_WIDTH: usize = 14;
const TOTAL_COL_WIDTH: usize = 16;
const RULE_WIDTH: usize = 90;
const HISTORY_RULE_WIDTH: usize = 97;
const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => run_live(),
        [flag] if flag == "--help" || flag == "-h" => {
            print_usage();
            Ok(())
        }
        [flag, period] if flag == "--history" => run_history(Some(period)),
        [flag] if flag == "--history" => run_history(None),
        [_, ..] => bail!("unrecognized arguments: {}\n{USAGE}", args.join(" ")),
    }
}

const USAGE: &str = "Usage:\n  monitor-cli                  live monitor (requires Administrator)\n  monitor-cli --history <today|7d|30d|all>   show usage history (no admin required)";

fn print_usage() {
    println!("{USAGE}");
}

/// Map a `--history` period argument to a [`TimeRange`] and display label.
fn parse_history_range(period: &str) -> Option<(TimeRange, &'static str)> {
    match period {
        "today" => Some((TimeRange::Today, "Today")),
        "7d" => Some((TimeRange::Last7Days, "Last 7 days")),
        "30d" => Some((TimeRange::Last30Days, "Last 30 days")),
        "all" => Some((TimeRange::AllTime, "All time")),
        _ => None,
    }
}

fn run_history(period: Option<&str>) -> Result<()> {
    let Some(period) = period else {
        bail!("--history requires a period: today, 7d, 30d, or all\n{USAGE}");
    };
    let Some((range, label)) = parse_history_range(period) else {
        bail!("invalid --history period '{period}': expected today, 7d, 30d, or all");
    };

    // History queries need no elevation: the database lives in the current
    // user's profile and SQLite handles concurrent access with the monitor.
    let store = HistoryStore::open_default()?;
    let records = store.query_app_usage(range)?;
    print!("{}", render_history_table(label, &records));
    Ok(())
}

fn run_live() -> Result<()> {
    if !is_elevated() {
        eprintln!("NetWatch requires Administrator privileges to capture network traffic via ETW.");
        eprintln!();
        eprintln!("Please open a terminal as Administrator (right-click the terminal icon ->");
        eprintln!("\"Run as administrator\"), then run this program again.");
        return Ok(());
    }

    let ansi = enable_ansi_support();

    let running = Arc::new(AtomicBool::new(true));
    let signal_flag = Arc::clone(&running);
    ctrlc::set_handler(move || {
        signal_flag.store(false, Ordering::SeqCst);
    })?;

    let mut monitor = NetworkMonitor::start()?;
    println!("NetWatch started. Capturing per-app network traffic...");
    println!("Press Ctrl+C to stop.");

    while running.load(Ordering::SeqCst) {
        if !sleep_interruptible(REFRESH_INTERVAL, &running) {
            break;
        }
        let snapshots = monitor.snapshot();
        draw_table(&snapshots, ansi)?;
    }

    monitor.stop();
    println!("NetWatch stopped. ETW session cleaned up.");
    Ok(())
}

/// Wait for `total`, waking periodically so Ctrl+C is noticed promptly.
/// Returns `false` if the running flag was cleared before the wait finished.
fn sleep_interruptible(total: Duration, running: &AtomicBool) -> bool {
    let mut remaining = total;
    while !remaining.is_zero() {
        if !running.load(Ordering::SeqCst) {
            return false;
        }
        let step = remaining.min(SLEEP_SLICE);
        std::thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
    running.load(Ordering::SeqCst)
}

fn draw_table(snapshots: &[AppTrafficSnapshot], ansi: bool) -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    if ansi {
        write!(stdout, "\x1b[2J\x1b[H")?;
    }
    write!(stdout, "{}", render_table(snapshots))?;
    stdout.flush()
}

fn render_table(snapshots: &[AppTrafficSnapshot]) -> String {
    let mut out = String::new();
    out.push_str("NetWatch - per-app network usage (Ctrl+C to stop)\n\n");
    out.push_str(&format!(
        "{:<name_w$} {:>col_w$} {:>col_w$} {:>total_w$} {:>col_w$}\n",
        "App Name",
        "Down Speed",
        "Up Speed",
        "Total Internet",
        "Total Local",
        name_w = NAME_WIDTH,
        col_w = COL_WIDTH,
        total_w = TOTAL_COL_WIDTH,
    ));
    out.push_str(&format!("{}\n", "-".repeat(RULE_WIDTH)));

    for snap in snapshots.iter().take(TOP_APPS) {
        out.push_str(&format!(
            "{:<name_w$} {:>col_w$} {:>col_w$} {:>total_w$} {:>col_w$}\n",
            fit_name(&snap.app_name, NAME_WIDTH),
            format_speed(snap.rx_speed_bps),
            format_speed(snap.tx_speed_bps),
            format_bytes(snap.total_internet_bytes()),
            format_bytes(snap.total_local_bytes()),
            name_w = NAME_WIDTH,
            col_w = COL_WIDTH,
            total_w = TOTAL_COL_WIDTH,
        ));
    }

    if snapshots.is_empty() {
        out.push_str("  (waiting for network activity...)\n");
    }

    let mut internet_rx = 0u64;
    let mut internet_tx = 0u64;
    let mut local = 0u64;
    for snap in snapshots {
        internet_rx = internet_rx.saturating_add(snap.internet_rx_bytes);
        internet_tx = internet_tx.saturating_add(snap.internet_tx_bytes);
        local = local.saturating_add(snap.total_local_bytes());
    }
    let internet_total = internet_rx.saturating_add(internet_tx);

    out.push('\n');
    out.push_str(&format!(
        "TOTAL Internet: {} (Down {} / Up {})   Local: {}",
        format_bytes(internet_total),
        format_bytes(internet_rx),
        format_bytes(internet_tx),
        format_bytes(local),
    ));
    if snapshots.len() > TOP_APPS {
        out.push_str(&format!(
            "   | Showing top {} of {} apps",
            TOP_APPS,
            snapshots.len()
        ));
    }
    out.push('\n');
    out
}

fn render_history_table(label: &str, records: &[AppUsageRecord]) -> String {
    let mut out = String::new();
    out.push_str(&format!("NetWatch usage history - {label}\n\n"));
    out.push_str(&format!(
        "{:<name_w$} {:<icon_w$} {:>col_w$} {:>col_w$} {:>total_w$} {:>col_w$}\n",
        "App Name",
        "Icon",
        "Internet Down",
        "Internet Up",
        "Total Internet",
        "Total Local",
        name_w = NAME_WIDTH,
        icon_w = ICON_WIDTH,
        col_w = COL_WIDTH,
        total_w = TOTAL_COL_WIDTH,
    ));
    out.push_str(&format!("{}\n", "-".repeat(HISTORY_RULE_WIDTH)));

    for record in records {
        out.push_str(&format!(
            "{:<name_w$} {:<icon_w$} {:>col_w$} {:>col_w$} {:>total_w$} {:>col_w$}\n",
            fit_name(&record.display_name, NAME_WIDTH),
            if record.has_icon { "[icon]" } else { "" },
            format_bytes(record.internet_rx),
            format_bytes(record.internet_tx),
            format_bytes(record.total_internet_bytes()),
            format_bytes(record.total_local_bytes()),
            name_w = NAME_WIDTH,
            icon_w = ICON_WIDTH,
            col_w = COL_WIDTH,
            total_w = TOTAL_COL_WIDTH,
        ));
    }

    if records.is_empty() {
        out.push_str("  No usage history recorded for this period.\n");
    }

    let mut internet_rx = 0u64;
    let mut internet_tx = 0u64;
    let mut local = 0u64;
    for record in records {
        internet_rx = internet_rx.saturating_add(record.internet_rx);
        internet_tx = internet_tx.saturating_add(record.internet_tx);
        local = local.saturating_add(record.total_local_bytes());
    }
    let internet_total = internet_rx.saturating_add(internet_tx);

    out.push('\n');
    out.push_str(&format!(
        "TOTAL Internet: {} (Down {} / Up {})   Local: {}   | Apps: {}",
        format_bytes(internet_total),
        format_bytes(internet_rx),
        format_bytes(internet_tx),
        format_bytes(local),
        records.len(),
    ));
    out.push('\n');
    out
}

fn fit_name(name: &str, width: usize) -> String {
    if name.chars().count() <= width {
        return name.to_string();
    }
    let mut out: String = name.chars().take(width.saturating_sub(1)).collect();
    out.push('~');
    out
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
}

fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0 B/s".to_string();
    }
    if bytes_per_sec < 1024.0 {
        return format!("{bytes_per_sec:.0} B/s");
    }
    let mut value = bytes_per_sec;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}/s", UNITS[unit])
}

fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        let _ = CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn enable_ansi_support() -> bool {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        SetConsoleMode,
    };

    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return false;
        }
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monitor_core::{AppTrafficSnapshot, AppUsageRecord, TimeRange};

    fn history_record(
        name: &str,
        has_icon: bool,
        internet_rx: u64,
        internet_tx: u64,
        local_rx: u64,
        local_tx: u64,
    ) -> AppUsageRecord {
        let key = format!("c:\\apps\\{}", name.to_lowercase());
        AppUsageRecord {
            exe_key: key.clone(),
            display_name: name.to_string(),
            exe_path: key,
            has_icon,
            internet_rx,
            internet_tx,
            local_rx,
            local_tx,
        }
    }

    fn snapshot(i: u64) -> AppTrafficSnapshot {
        AppTrafficSnapshot {
            app_name: format!("app{i}.exe"),
            exe_path: format!("c:\\apps\\app{i}.exe"),
            internet_rx_bytes: 1024 * (i + 1),
            internet_tx_bytes: 512,
            local_rx_bytes: 256,
            local_tx_bytes: 0,
            rx_speed_bps: 1536.0,
            tx_speed_bps: 2.5 * 1024.0 * 1024.0,
        }
    }

    #[test]
    fn format_bytes_uses_human_readable_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.00 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
        assert_eq!(format_bytes(2 * 1024u64.pow(4)), "2.00 TB");
    }

    #[test]
    fn format_speed_uses_human_readable_units() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(-1.0), "0 B/s");
        assert_eq!(format_speed(f64::NAN), "0 B/s");
        assert_eq!(format_speed(512.0), "512 B/s");
        assert_eq!(format_speed(1536.0), "1.50 KB/s");
        assert_eq!(format_speed(2.5 * 1024.0 * 1024.0), "2.50 MB/s");
    }

    #[test]
    fn render_table_limits_rows_and_shows_totals() {
        let snapshots: Vec<_> = (0..20).map(snapshot).collect();
        let table = render_table(&snapshots);

        assert!(table.contains("app0.exe"));
        assert!(table.contains("app14.exe"));
        assert!(!table.contains("app15.exe"));
        assert!(table.contains("1.50 KB/s"));
        assert!(table.contains("2.50 MB/s"));
        assert!(table.contains("Showing top 15 of 20 apps"));

        // Totals cover every app, not just the 15 visible rows.
        let expected_internet = (0..20u64).map(|i| 1024 * (i + 1) + 512).sum::<u64>();
        let expected_local = 20 * 256;
        assert!(table.contains(&format!(
            "TOTAL Internet: {}",
            format_bytes(expected_internet)
        )));
        assert!(table.contains(&format!("Local: {}", format_bytes(expected_local))));
    }

    #[test]
    fn render_table_truncates_long_app_names() {
        let mut snap = snapshot(0);
        snap.app_name = "a".repeat(40);
        let table = render_table(&[snap]);
        assert!(table.contains(&format!("{}~", "a".repeat(27))));
        assert!(!table.contains(&"a".repeat(40)));
    }

    #[test]
    fn render_table_handles_no_traffic_yet() {
        let table = render_table(&[]);
        assert!(table.contains("waiting for network activity"));
        assert!(table.contains("TOTAL Internet: 0 B"));
    }

    #[test]
    fn parse_history_range_maps_cli_periods() {
        assert_eq!(
            parse_history_range("today"),
            Some((TimeRange::Today, "Today"))
        );
        assert_eq!(
            parse_history_range("7d"),
            Some((TimeRange::Last7Days, "Last 7 days"))
        );
        assert_eq!(
            parse_history_range("30d"),
            Some((TimeRange::Last30Days, "Last 30 days"))
        );
        assert_eq!(
            parse_history_range("all"),
            Some((TimeRange::AllTime, "All time"))
        );
        assert_eq!(parse_history_range(""), None);
        assert_eq!(parse_history_range("yesterday"), None);
        assert_eq!(parse_history_range("TODAY"), None);
    }

    #[test]
    fn render_history_table_shows_columns_icon_indicator_and_totals() {
        let records = vec![
            history_record("chrome.exe", true, 1024 * 1024, 512 * 1024, 2048, 1024),
            history_record("game.exe", false, 3 * 1024 * 1024 * 1024, 0, 0, 0),
        ];
        let table = render_history_table("Last 7 days", &records);

        assert!(table.contains("NetWatch usage history - Last 7 days"));
        for header in [
            "App Name",
            "Icon",
            "Internet Down",
            "Internet Up",
            "Total Internet",
            "Total Local",
        ] {
            assert!(table.contains(header), "missing header {header}");
        }
        assert_eq!(table.matches("[icon]").count(), 1);

        let chrome_line = table.lines().find(|l| l.contains("chrome.exe")).unwrap();
        assert!(chrome_line.contains("[icon]"));
        assert!(chrome_line.contains("1.00 MB"));
        assert!(chrome_line.contains("512.00 KB"));
        assert!(chrome_line.contains("1.50 MB"));
        assert!(chrome_line.contains("3.00 KB"));

        let game_line = table.lines().find(|l| l.contains("game.exe")).unwrap();
        assert!(!game_line.contains("[icon]"));
        assert!(game_line.contains("3.00 GB"));

        let expected_internet = 1024 * 1024 + 512 * 1024 + 3 * 1024 * 1024 * 1024;
        assert!(table.contains(&format!(
            "TOTAL Internet: {}",
            format_bytes(expected_internet)
        )));
        assert!(table.contains(&format!("Local: {}", format_bytes(3072))));
        assert!(table.contains("Apps: 2"));
    }

    #[test]
    fn render_history_table_handles_empty_history() {
        let table = render_history_table("Today", &[]);
        assert!(table.contains("NetWatch usage history - Today"));
        assert!(table.contains("No usage history recorded for this period."));
        assert!(!table.contains("[icon]"));
    }
}

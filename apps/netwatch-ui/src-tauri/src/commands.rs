//! Tauri IPC commands plus testable cores over `HistoryStore`.

use crate::dto::{
    AppStatusDto, AppTrafficSnapshotDto, AppUsageRecordDto, SettingsDto, TimelineBucketDto,
    parse_history_range,
};
use crate::state::{AppState, lock};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use monitor_core::HistoryStore;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, State};

/// Query per-app usage for a range string, converting rows to DTOs.
pub(crate) fn history_apps_for_range(
    store: &HistoryStore,
    range: &str,
) -> Result<Vec<AppUsageRecordDto>, String> {
    let range = parse_history_range(range)?;
    let records = store
        .query_app_usage(range)
        .map_err(|err| format!("failed to query app usage: {err}"))?;
    Ok(records.iter().map(AppUsageRecordDto::from).collect())
}

/// Query hourly timeline totals for a range string, converting rows to DTOs.
pub(crate) fn history_timeline_for_range(
    store: &HistoryStore,
    range: &str,
) -> Result<Vec<TimelineBucketDto>, String> {
    let range = parse_history_range(range)?;
    let buckets = store
        .query_timeline(range)
        .map_err(|err| format!("failed to query timeline: {err}"))?;
    Ok(buckets.iter().map(TimelineBucketDto::from).collect())
}

/// Encode PNG bytes as a `data:image/png;base64,...` URI.
pub(crate) fn icon_data_uri(bytes: Option<Vec<u8>>) -> Option<String> {
    bytes.map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

/// Look up a cached app icon and encode it for the frontend.
pub(crate) fn app_icon_data_uri(
    store: &HistoryStore,
    exe_key: &str,
) -> Result<Option<String>, String> {
    let bytes = store
        .get_app_icon(exe_key)
        .map_err(|err| format!("failed to read app icon: {err}"))?;
    Ok(icon_data_uri(bytes))
}

/// Build the Settings DTO from a history store and the slow OS probes.
pub(crate) fn settings_snapshot(
    store: &HistoryStore,
    autostart_enabled: bool,
    is_admin: bool,
) -> SettingsDto {
    SettingsDto {
        autostart_enabled,
        is_admin,
        db_path: store.db_path().display().to_string(),
        db_size_bytes: store.db_file_size_bytes(),
    }
}

/// Folder that holds the history database (falls back to the default
/// `%LOCALAPPDATA%\NetWatch` location for an in-memory fallback store).
pub(crate) fn data_folder_for(db_path: &Path) -> PathBuf {
    if db_path == Path::new(":memory:") {
        return monitor_core::default_db_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
    }
    match db_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn open_folder_using<P, S>(folder: &Path, prepare: P, spawn: S) -> Result<(), String>
where
    P: FnOnce(&Path) -> std::io::Result<()>,
    S: FnOnce(&Path) -> std::io::Result<()>,
{
    prepare(folder).map_err(|err| {
        format!(
            "failed to prepare data folder '{}': {err}",
            folder.display()
        )
    })?;
    spawn(folder).map_err(|err| format!("failed to open data folder in Explorer: {err}"))
}

/// Ensure `folder` exists and open it in Windows Explorer.
pub(crate) fn open_folder_in_explorer(folder: &Path) -> Result<(), String> {
    open_folder_using(
        folder,
        |folder| std::fs::create_dir_all(folder),
        |folder| Command::new("explorer.exe").arg(folder).spawn().map(|_| ()),
    )
}

/// Clear all history rows (and cached icons) from `store`.
pub(crate) fn clear_history_in(store: &HistoryStore) -> Result<(), String> {
    store
        .clear_history()
        .map_err(|err| format!("failed to clear history: {err}"))
}

/// Running application version embedded at compile time.
pub(crate) fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
pub(crate) fn get_app_status(state: State<'_, AppState>) -> AppStatusDto {
    state.status()
}

#[tauri::command]
pub(crate) fn get_live_snapshot(state: State<'_, AppState>) -> Vec<AppTrafficSnapshotDto> {
    state.live_snapshot()
}

#[tauri::command(async)]
pub(crate) fn get_history_apps(
    range: String,
    state: State<'_, AppState>,
) -> Result<Vec<AppUsageRecordDto>, String> {
    history_apps_for_range(&lock(&state.history), &range)
}

#[tauri::command(async)]
pub(crate) fn get_history_timeline(
    range: String,
    state: State<'_, AppState>,
) -> Result<Vec<TimelineBucketDto>, String> {
    history_timeline_for_range(&lock(&state.history), &range)
}

#[tauri::command(async)]
pub(crate) fn get_app_icon(
    exe_key: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    app_icon_data_uri(&lock(&state.history), &exe_key)
}

#[tauri::command]
pub(crate) fn restart_as_admin(app: AppHandle) -> Result<bool, String> {
    crate::elevate::restart_as_admin(&app)
}

#[tauri::command(async)]
pub(crate) fn get_settings(state: State<'_, AppState>) -> SettingsDto {
    let autostart_enabled = crate::autostart::is_autostart_enabled();
    let is_admin = crate::elevate::is_admin();
    let store = lock(&state.history);
    settings_snapshot(&store, autostart_enabled, is_admin)
}

#[tauri::command(async)]
pub(crate) fn set_autostart(enabled: bool) -> Result<bool, String> {
    crate::autostart::set_autostart(enabled)?;
    Ok(enabled)
}

#[tauri::command(async)]
pub(crate) fn open_data_folder(state: State<'_, AppState>) -> Result<(), String> {
    let db_path = {
        let store = lock(&state.history);
        store.db_path().to_path_buf()
    };
    open_folder_in_explorer(&data_folder_for(&db_path))
}

#[tauri::command(async)]
pub(crate) fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    let store = lock(&state.history);
    clear_history_in(&store)
}

#[tauri::command]
pub(crate) fn get_app_version() -> String {
    app_version()
}

/// Allow the app to exit and stop background capture before the Windows
/// updater installer takes over. The final SQLite flush and ETW cleanup run
/// here; the process stays alive until `update.install()` closes it.
#[tauri::command(async)]
pub(crate) fn prepare_for_update(state: State<'_, AppState>) -> Result<(), String> {
    state.prepare_for_update();
    Ok(())
}

/// Roll back `prepare_for_update` when installation fails before closing.
/// Restarts live capture and its ticker if capture was active beforehand.
#[tauri::command(async)]
pub(crate) fn abort_update_exit(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.abort_update_exit() {
        crate::start_live_capture(&app)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{AppUsageRecordDto, TimelineBucketDto};
    use chrono::Utc;
    use monitor_core::HistoryStore;
    use rusqlite::{Connection, params};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "netwatch-commands-{}-{}-{}",
                std::process::id(),
                label,
                n
            ));
            let _ = std::fs::remove_dir_all(&path);
            Self { path }
        }

        fn db_path(&self) -> PathBuf {
            self.path.join("usage.db")
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    const CHROME_KEY: &str = r"c:\apps\chrome.exe";
    const GAME_KEY: &str = r"c:\apps\game.exe";
    const ICON_BYTES: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 9, 8, 7];

    struct Seeded {
        _guard: TempDirGuard,
        store: HistoryStore,
        bucket_now: i64,
        bucket_old: i64,
    }

    fn seeded_store() -> Seeded {
        let guard = TempDirGuard::new("seeded");
        let path = guard.db_path();
        let store = HistoryStore::open(&path).expect("open history store");
        let now = Utc::now().timestamp();
        let bucket_now = now - now.rem_euclid(3_600);
        let bucket_old = bucket_now - 20 * 86_400;

        let seed = Connection::open(&path).expect("open seed connection");
        seed.execute(
            "INSERT INTO apps (id, exe_key, display_name, exe_path, icon_png, first_seen_ts, last_seen_ts)
             VALUES (?1, ?2, ?3, ?2, ?4, ?5, ?5)",
            params![1, CHROME_KEY, "chrome.exe", ICON_BYTES, now],
        )
        .unwrap();
        seed.execute(
            "INSERT INTO apps (id, exe_key, display_name, exe_path, icon_png, first_seen_ts, last_seen_ts)
             VALUES (?1, ?2, ?3, ?2, ?4, ?5, ?5)",
            params![2, GAME_KEY, "game.exe", Option::<Vec<u8>>::None, now],
        )
        .unwrap();
        for (app_id, bucket_ts, rx, tx, lrx, ltx) in [
            (1, bucket_now, 1000, 500, 20, 10),
            (2, bucket_now, 2000, 0, 0, 0),
            (2, bucket_old, 99_999, 777, 5, 6),
        ] {
            seed.execute(
                "INSERT INTO usage_hourly (app_id, bucket_ts, internet_rx, internet_tx, local_rx, local_tx)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![app_id, bucket_ts, rx, tx, lrx, ltx],
            )
            .unwrap();
        }

        Seeded {
            _guard: guard,
            store,
            bucket_now,
            bucket_old,
        }
    }

    fn chrome_record(internet_rx: u64, internet_tx: u64) -> AppUsageRecordDto {
        AppUsageRecordDto {
            exe_key: CHROME_KEY.to_string(),
            display_name: "chrome.exe".to_string(),
            exe_path: CHROME_KEY.to_string(),
            has_icon: true,
            internet_rx,
            internet_tx,
            local_rx: 20,
            local_tx: 10,
            vpn_rx: 0,
            vpn_tx: 0,
        }
    }

    fn game_record(
        internet_rx: u64,
        internet_tx: u64,
        local_rx: u64,
        local_tx: u64,
    ) -> AppUsageRecordDto {
        AppUsageRecordDto {
            exe_key: GAME_KEY.to_string(),
            display_name: "game.exe".to_string(),
            exe_path: GAME_KEY.to_string(),
            has_icon: false,
            internet_rx,
            internet_tx,
            local_rx,
            local_tx,
            vpn_rx: 0,
            vpn_tx: 0,
        }
    }

    #[test]
    fn history_apps_maps_ranges_sorts_by_internet_total_and_sets_has_icon() {
        let seeded = seeded_store();
        let store = &seeded.store;

        // Today: both apps, sorted by total Internet desc; fields mirror SQLite.
        let today = history_apps_for_range(store, "today").expect("today usage");
        assert_eq!(
            today,
            vec![game_record(2000, 0, 0, 0), chrome_record(1000, 500)]
        );

        // Last 7 days excludes the 20-day-old bucket.
        let week = history_apps_for_range(store, "7d").expect("7d usage");
        assert_eq!(
            week,
            vec![game_record(2000, 0, 0, 0), chrome_record(1000, 500)]
        );

        // Last 30 days and all time include the old bucket.
        for range in ["30d", "all"] {
            let records = history_apps_for_range(store, range).expect("long-range usage");
            assert_eq!(
                records,
                vec![
                    game_record(99_999 + 2000, 777, 5, 6),
                    chrome_record(1000, 500)
                ],
                "range {range}"
            );
        }
    }

    #[test]
    fn history_timeline_returns_hourly_totals_in_ascending_order_for_each_range() {
        let seeded = seeded_store();
        let store = &seeded.store;
        let now_bucket = TimelineBucketDto {
            bucket_ts: seeded.bucket_now,
            internet_rx: 3000,
            internet_tx: 500,
            local_rx: 20,
            local_tx: 10,
            vpn_rx: 0,
            vpn_tx: 0,
        };
        let old_bucket = TimelineBucketDto {
            bucket_ts: seeded.bucket_old,
            internet_rx: 99_999,
            internet_tx: 777,
            local_rx: 5,
            local_tx: 6,
            vpn_rx: 0,
            vpn_tx: 0,
        };

        assert_eq!(
            history_timeline_for_range(store, "today").unwrap(),
            vec![now_bucket.clone()]
        );
        assert_eq!(
            history_timeline_for_range(store, "7d").unwrap(),
            vec![now_bucket.clone()]
        );
        assert_eq!(
            history_timeline_for_range(store, "30d").unwrap(),
            vec![old_bucket.clone(), now_bucket.clone()]
        );
        assert_eq!(
            history_timeline_for_range(store, "all").unwrap(),
            vec![old_bucket, now_bucket]
        );
    }

    #[test]
    fn history_queries_return_vpn_fields_and_sort_by_combined_external_bytes() {
        let guard = TempDirGuard::new("vpn-history");
        let path = guard.db_path();
        let store = HistoryStore::open(&path).expect("open history store");
        let now = Utc::now().timestamp();
        let bucket_now = now - now.rem_euclid(3_600);
        let seed = Connection::open(&path).expect("open seed connection");
        for (id, key, name) in [
            (1, r"c:\apps\direct.exe", "direct.exe"),
            (2, r"c:\apps\tunnel.exe", "tunnel.exe"),
        ] {
            seed.execute(
                "INSERT INTO apps (id, exe_key, display_name, exe_path, first_seen_ts, last_seen_ts)
                 VALUES (?1, ?2, ?3, ?2, ?4, ?4)",
                params![id, key, name, now],
            )
            .unwrap();
        }
        // direct.exe has 1100 external bytes; tunnel.exe has 150 direct + 2000 VPN = 2150.
        seed.execute(
            "INSERT INTO usage_hourly
                 (app_id, bucket_ts, internet_rx, internet_tx, local_rx, local_tx, vpn_rx, vpn_tx)
             VALUES (1, ?1, 1000, 100, 0, 0, 0, 0),
                    (2, ?1, 100, 50, 0, 0, 1500, 500)",
            params![bucket_now],
        )
        .unwrap();
        drop(seed);

        let apps = history_apps_for_range(&store, "today").unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].exe_key, r"c:\apps\tunnel.exe");
        assert_eq!((apps[0].internet_rx, apps[0].internet_tx), (100, 50));
        assert_eq!((apps[0].vpn_rx, apps[0].vpn_tx), (1500, 500));
        assert_eq!(apps[1].exe_key, r"c:\apps\direct.exe");
        assert_eq!((apps[1].vpn_rx, apps[1].vpn_tx), (0, 0));

        let timeline = history_timeline_for_range(&store, "today").unwrap();
        assert_eq!(
            timeline,
            vec![TimelineBucketDto {
                bucket_ts: bucket_now,
                internet_rx: 1100,
                internet_tx: 150,
                local_rx: 0,
                local_tx: 0,
                vpn_rx: 1500,
                vpn_tx: 500,
            }]
        );
    }

    #[test]
    fn invalid_range_strings_are_rejected_with_helpful_errors() {
        let seeded = seeded_store();
        for bad in ["", "week", "TODAY"] {
            let apps_err =
                history_apps_for_range(&seeded.store, bad).expect_err("reject bad range");
            assert!(
                apps_err.contains("invalid history range"),
                "got: {apps_err}"
            );
            let timeline_err =
                history_timeline_for_range(&seeded.store, bad).expect_err("reject bad range");
            assert!(
                timeline_err.contains("invalid history range"),
                "got: {timeline_err}"
            );
        }
    }

    #[test]
    fn app_icon_returns_png_data_uri_or_none() {
        let seeded = seeded_store();
        let store = &seeded.store;

        let icon = app_icon_data_uri(store, CHROME_KEY)
            .expect("icon query")
            .expect("chrome icon");
        let expected = format!("data:image/png;base64,{}", STANDARD.encode(ICON_BYTES));
        assert_eq!(icon, expected);
        assert!(icon.starts_with("data:image/png;base64,"));

        let decoded = STANDARD
            .decode(icon.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        assert_eq!(decoded, ICON_BYTES);

        assert_eq!(app_icon_data_uri(store, GAME_KEY).unwrap(), None);
        assert_eq!(
            app_icon_data_uri(store, r"c:\apps\missing.exe").unwrap(),
            None
        );
    }

    #[test]
    fn icon_data_uri_encodes_optional_bytes() {
        assert_eq!(icon_data_uri(None), None);
        assert_eq!(
            icon_data_uri(Some(b"abc".to_vec())),
            Some("data:image/png;base64,YWJj".to_string())
        );
    }

    #[test]
    fn storage_failures_surface_as_command_errors() {
        let guard = TempDirGuard::new("broken");
        let path = guard.db_path();
        let store = HistoryStore::open(&path).expect("open history store");
        // Remove the schema underneath the open connection to force query errors.
        Connection::open(&path)
            .unwrap()
            .execute_batch("DROP TABLE usage_hourly; DROP TABLE apps;")
            .unwrap();

        let apps_err = history_apps_for_range(&store, "today").expect_err("query must fail");
        assert!(
            apps_err.contains("failed to query app usage"),
            "got: {apps_err}"
        );
        let timeline_err = history_timeline_for_range(&store, "all").expect_err("query must fail");
        assert!(
            timeline_err.contains("failed to query timeline"),
            "got: {timeline_err}"
        );
        let icon_err = app_icon_data_uri(&store, CHROME_KEY).expect_err("icon query must fail");
        assert!(
            icon_err.contains("failed to read app icon"),
            "got: {icon_err}"
        );
    }

    #[test]
    fn settings_snapshot_reports_db_path_size_and_flags() {
        let seeded = seeded_store();
        let dto = settings_snapshot(&seeded.store, true, false);
        assert!(dto.autostart_enabled);
        assert!(!dto.is_admin);
        assert_eq!(dto.db_path, seeded._guard.db_path().display().to_string());
        assert!(dto.db_size_bytes > 0, "a seeded on-disk db has a size");

        let memory = HistoryStore::open(":memory:").expect("memory store");
        let dto = settings_snapshot(&memory, false, true);
        assert!(!dto.autostart_enabled);
        assert!(dto.is_admin);
        assert_eq!(dto.db_path, ":memory:");
        assert_eq!(dto.db_size_bytes, 0);
    }

    #[test]
    fn data_folder_for_returns_parent_for_files_and_default_for_memory() {
        let db = Path::new(r"C:\Users\me\AppData\Local\NetWatch\usage.db");
        assert_eq!(
            data_folder_for(db),
            PathBuf::from(r"C:\Users\me\AppData\Local\NetWatch")
        );
        assert_eq!(data_folder_for(Path::new("usage.db")), PathBuf::from("."));

        let expected = monitor_core::default_db_path()
            .parent()
            .expect("default db path has a parent")
            .to_path_buf();
        assert_eq!(data_folder_for(Path::new(":memory:")), expected);
    }

    #[test]
    fn open_folder_using_prepares_directory_then_spawns_and_maps_errors() {
        let guard = TempDirGuard::new("folder");
        let folder = guard.path.join("nested").join("data");
        let seen = std::cell::RefCell::new(Vec::new());
        let result = open_folder_using(
            &folder,
            |path| {
                seen.borrow_mut().push(("prepare", path.to_path_buf()));
                std::fs::create_dir_all(path)
            },
            |path| {
                seen.borrow_mut().push(("spawn", path.to_path_buf()));
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert!(folder.is_dir());
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], ("prepare", folder.clone()));
        assert_eq!(seen[1], ("spawn", folder.clone()));
        drop(seen);

        // A prepare failure stops before spawning and includes the reason.
        let err = open_folder_using(
            Path::new(r"Z:\netwatch\missing"),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "denied",
                ))
            },
            |_| panic!("spawn must not run when prepare fails"),
        )
        .expect_err("prepare failure");
        assert!(err.contains("failed to prepare data folder"), "got: {err}");
        assert!(err.contains("denied"), "got: {err}");

        // A spawn failure is reported with a friendly prefix.
        let err = open_folder_using(
            Path::new("data"),
            |_| Ok(()),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no explorer",
                ))
            },
        )
        .expect_err("spawn failure");
        assert!(
            err.contains("failed to open data folder in Explorer"),
            "got: {err}"
        );
        assert!(err.contains("no explorer"), "got: {err}");
    }

    #[test]
    fn clear_history_in_removes_rows_icons_and_reclaims_space() {
        let guard = TempDirGuard::new("clear-command");
        let path = guard.db_path();
        let store = HistoryStore::open(&path).expect("open history store");
        let now = Utc::now().timestamp();
        let bucket_now = now - now.rem_euclid(3_600);
        let seed = Connection::open(&path).expect("open seed connection");
        seed.execute(
            "INSERT INTO apps (id, exe_key, display_name, exe_path, icon_png, first_seen_ts, last_seen_ts)
             VALUES (1, ?1, 'chrome.exe', ?1, zeroblob(200000), ?2, ?2)",
            params![CHROME_KEY, now],
        )
        .unwrap();
        seed.execute(
            "INSERT INTO usage_hourly (app_id, bucket_ts, internet_rx, internet_tx, local_rx, local_tx)
             VALUES (1, ?1, 1000, 500, 20, 10)",
            params![bucket_now],
        )
        .unwrap();
        drop(seed);

        assert_eq!(history_apps_for_range(&store, "all").unwrap().len(), 1);
        assert!(app_icon_data_uri(&store, CHROME_KEY).unwrap().is_some());
        let before = store.db_file_size_bytes();
        assert!(before > 200_000, "expected a padded database, got {before}");

        clear_history_in(&store).expect("clear history");

        assert!(history_apps_for_range(&store, "today").unwrap().is_empty());
        assert!(history_apps_for_range(&store, "all").unwrap().is_empty());
        assert!(
            history_timeline_for_range(&store, "all")
                .unwrap()
                .is_empty()
        );
        assert_eq!(app_icon_data_uri(&store, CHROME_KEY).unwrap(), None);
        let after = store.db_file_size_bytes();
        assert!(
            after < before,
            "clearing should reclaim space: before={before}, after={after}"
        );
    }

    #[test]
    fn get_app_version_returns_the_compiled_package_version() {
        let version = get_app_version();
        assert_eq!(version, app_version());
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        assert_eq!(version, "1.1.0");
        assert_eq!(version.split('.').count(), 3);
    }

    #[test]
    fn clear_history_errors_are_wrapped_for_the_frontend() {
        let guard = TempDirGuard::new("clear-broken");
        let path = guard.db_path();
        let store = HistoryStore::open(&path).expect("open history store");
        Connection::open(&path)
            .unwrap()
            .execute_batch("DROP TABLE usage_hourly; DROP TABLE apps;")
            .unwrap();
        let err = clear_history_in(&store).expect_err("clear must fail without schema");
        assert!(err.contains("failed to clear history"), "got: {err}");
    }
}

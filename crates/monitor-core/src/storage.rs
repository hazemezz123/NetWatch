//! SQLite persistence for per-app hourly traffic history and icon cache.

use crate::aggregator::AppDelta;
use crate::icons::IconCache;
use chrono::{DateTime, Duration as ChronoDuration, Local, TimeZone};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS apps (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    exe_key       TEXT NOT NULL UNIQUE,
    display_name  TEXT NOT NULL,
    exe_path      TEXT NOT NULL,
    icon_png      BLOB,
    first_seen_ts INTEGER NOT NULL,
    last_seen_ts  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS usage_hourly (
    app_id      INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
    bucket_ts   INTEGER NOT NULL,
    internet_rx INTEGER NOT NULL DEFAULT 0,
    internet_tx INTEGER NOT NULL DEFAULT 0,
    local_rx    INTEGER NOT NULL DEFAULT 0,
    local_tx    INTEGER NOT NULL DEFAULT 0,
    vpn_rx      INTEGER NOT NULL DEFAULT 0,
    vpn_tx      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (app_id, bucket_ts)
);

CREATE INDEX IF NOT EXISTS idx_usage_hourly_bucket_ts ON usage_hourly(bucket_ts);
";

/// Errors returned by [`HistoryStore`] operations.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// SQLite reported an error.
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The parent directory of the database file could not be created.
    #[error("failed to create database directory {}: {source}", path.display())]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Default database location: `%LOCALAPPDATA%\NetWatch\usage.db`.
///
/// Falls back to the system temp directory if `LOCALAPPDATA` is not set.
pub fn default_db_path() -> PathBuf {
    if let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
        PathBuf::from(base).join("NetWatch").join("usage.db")
    } else {
        std::env::temp_dir().join("NetWatch").join("usage.db")
    }
}

/// Truncate a Unix timestamp (seconds) to the start of its UTC hour.
pub(crate) fn hour_bucket(ts: i64) -> i64 {
    ts - ts.rem_euclid(3_600)
}

/// Time window used by the history query APIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeRange {
    /// Today since local midnight.
    Today,
    /// Today plus the previous six local calendar days.
    Last7Days,
    /// Today plus the previous 29 local calendar days.
    Last30Days,
    /// No bounds.
    AllTime,
    /// Inclusive custom range of Unix timestamps in seconds.
    Custom { start_ts: i64, end_ts: i64 },
}

impl TimeRange {
    /// Resolve this range into inclusive `(start_ts, end_ts)` Unix timestamps.
    fn bounds(&self, now: &DateTime<Local>) -> (i64, i64) {
        match *self {
            TimeRange::Today => (local_midnight_ts(now, 0), now.timestamp()),
            TimeRange::Last7Days => (local_midnight_ts(now, 6), now.timestamp()),
            TimeRange::Last30Days => (local_midnight_ts(now, 29), now.timestamp()),
            TimeRange::AllTime => (i64::MIN, i64::MAX),
            TimeRange::Custom { start_ts, end_ts } => (start_ts, end_ts),
        }
    }
}

/// Unix timestamp of local midnight `days_back` days before `now`.
fn local_midnight_ts(now: &DateTime<Local>, days_back: i64) -> i64 {
    let date = now.date_naive() - ChronoDuration::days(days_back);
    let Some(naive) = date.and_hms_opt(0, 0, 0) else {
        return now.timestamp() - days_back * 86_400;
    };
    if let Some(midnight) = Local.from_local_datetime(&naive).earliest() {
        return midnight.timestamp();
    }
    // Midnight falls in a DST gap (rare): the day effectively starts at the
    // next valid local time.
    let after_gap = naive + ChronoDuration::hours(1);
    Local
        .from_local_datetime(&after_gap)
        .earliest()
        .map(|dt| dt.timestamp())
        .unwrap_or_else(|| naive.and_utc().timestamp())
}

/// Aggregated usage for one application within a [`TimeRange`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUsageRecord {
    /// Normalized lowercase executable path or fallback key.
    pub exe_key: String,
    /// Human-readable application name.
    pub display_name: String,
    /// Executable path (or fallback key) stored for the app.
    pub exe_path: String,
    /// Whether a cached PNG icon is stored for this app.
    pub has_icon: bool,
    /// Internet bytes received in the range.
    pub internet_rx: u64,
    /// Internet bytes sent in the range.
    pub internet_tx: u64,
    /// Local/LAN bytes received in the range.
    pub local_rx: u64,
    /// Local/LAN bytes sent in the range.
    pub local_tx: u64,
    /// VPN-tunneled bytes received in the range.
    pub vpn_rx: u64,
    /// VPN-tunneled bytes sent in the range.
    pub vpn_tx: u64,
}

impl AppUsageRecord {
    /// Total Internet bytes (received + sent) in the range.
    pub fn total_internet_bytes(&self) -> u64 {
        self.internet_rx.saturating_add(self.internet_tx)
    }

    /// Total local/LAN bytes (received + sent) in the range.
    pub fn total_local_bytes(&self) -> u64 {
        self.local_rx.saturating_add(self.local_tx)
    }

    /// Total VPN-tunneled bytes (received + sent) in the range.
    pub fn total_vpn_bytes(&self) -> u64 {
        self.vpn_rx.saturating_add(self.vpn_tx)
    }

    /// Total external (direct Internet + VPN-tunneled) bytes in the range.
    pub fn total_external_bytes(&self) -> u64 {
        self.total_internet_bytes()
            .saturating_add(self.total_vpn_bytes())
    }
}

/// Hourly totals across all applications, used for timeline charts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineBucket {
    /// Start of the hour (Unix timestamp, seconds, UTC-hour aligned).
    pub bucket_ts: i64,
    /// Internet bytes received during the hour.
    pub internet_rx: u64,
    /// Internet bytes sent during the hour.
    pub internet_tx: u64,
    /// Local/LAN bytes received during the hour.
    pub local_rx: u64,
    /// Local/LAN bytes sent during the hour.
    pub local_tx: u64,
    /// VPN-tunneled bytes received during the hour.
    pub vpn_rx: u64,
    /// VPN-tunneled bytes sent during the hour.
    pub vpn_tx: u64,
}

impl TimelineBucket {
    /// Total Internet bytes (received + sent) in this bucket.
    pub fn total_internet_bytes(&self) -> u64 {
        self.internet_rx.saturating_add(self.internet_tx)
    }

    /// Total local/LAN bytes (received + sent) in this bucket.
    pub fn total_local_bytes(&self) -> u64 {
        self.local_rx.saturating_add(self.local_tx)
    }

    /// Total VPN-tunneled bytes (received + sent) in this bucket.
    pub fn total_vpn_bytes(&self) -> u64 {
        self.vpn_rx.saturating_add(self.vpn_tx)
    }

    /// Total external (direct Internet + VPN-tunneled) bytes in this bucket.
    pub fn total_external_bytes(&self) -> u64 {
        self.total_internet_bytes()
            .saturating_add(self.total_vpn_bytes())
    }
}

/// SQLite-backed usage history store.
///
/// Can be opened without Administrator privileges for read-only queries (the CLI
/// `--history` mode), and is also used by the live monitor's flusher thread.
pub struct HistoryStore {
    conn: Connection,
    path: PathBuf,
}

impl HistoryStore {
    /// Open (or create) the history database at `path`, creating parent
    /// directories and the schema as needed. `:memory:` opens a transient
    /// in-memory database.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if path != Path::new(":memory:")
            && let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|source| StorageError::CreateDir {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let conn = Connection::open(path)?;
        let store = Self {
            conn,
            path: path.to_path_buf(),
        };
        store.configure()?;
        Ok(store)
    }

    /// The path this store was opened with (or `:memory:` for an in-memory store).
    pub fn db_path(&self) -> &Path {
        &self.path
    }

    /// Total on-disk size of the database: the main `.db` file plus its
    /// `-wal` and `-shm` sidecars when present. An in-memory store is 0.
    pub fn db_file_size_bytes(&self) -> u64 {
        if self.path == Path::new(":memory:") {
            return 0;
        }
        let mut total = 0u64;
        for candidate in [
            self.path.clone(),
            sidecar_path(&self.path, "-wal"),
            sidecar_path(&self.path, "-shm"),
        ] {
            if let Ok(meta) = fs::metadata(&candidate) {
                total = total.saturating_add(meta.len());
            }
        }
        total
    }

    /// Delete every recorded app, usage bucket, and cached icon, then vacuum
    /// the database so the freed pages are returned to the filesystem.
    pub fn clear_history(&self) -> Result<(), StorageError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM usage_hourly", [])?;
        tx.execute("DELETE FROM apps", [])?;
        tx.commit()?;

        // VACUUM cannot run inside a transaction. In WAL mode the rewritten
        // pages first land in the write-ahead log, so truncating the WAL
        // afterwards is what actually shrinks the files on disk.
        self.conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// Open the default database at `%LOCALAPPDATA%\NetWatch\usage.db`.
    pub fn open_default() -> Result<Self, StorageError> {
        Self::open(default_db_path())
    }

    fn configure(&self) -> Result<(), StorageError> {
        // Wait for concurrent writers/readers (e.g. CLI history reading while
        // the monitor's flusher is committing).
        self.conn.busy_timeout(Duration::from_secs(5))?;
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.execute_batch(SCHEMA_SQL)?;
        self.migrate_usage_hourly_vpn_columns()?;
        Ok(())
    }

    /// Non-destructively add the v1.1.0 `vpn_rx`/`vpn_tx` columns to databases
    /// created by v1.0.0, preserving every existing row.
    fn migrate_usage_hourly_vpn_columns(&self) -> Result<(), StorageError> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(usage_hourly)")?;
        let columns: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);

        for column in ["vpn_rx", "vpn_tx"] {
            if !columns.iter().any(|existing| existing == column) {
                self.conn.execute(
                    &format!(
                        "ALTER TABLE usage_hourly ADD COLUMN {column} INTEGER NOT NULL DEFAULT 0"
                    ),
                    [],
                )?;
            }
        }
        Ok(())
    }

    /// Persist drained deltas in a single transaction, attributing them to the
    /// hour bucket containing `now_ts`.
    ///
    /// Apps are inserted on first sight (with lazily extracted icon PNGs) and
    /// their `last_seen_ts` is bumped on every flush. Usage rows are upserted
    /// and accumulated per `(app_id, bucket_ts)`.
    pub(crate) fn flush_deltas(
        &mut self,
        deltas: &[AppDelta],
        icons: &mut IconCache,
        now_ts: i64,
    ) -> Result<(), StorageError> {
        if deltas.is_empty() {
            return Ok(());
        }
        let bucket_ts = hour_bucket(now_ts);
        let tx = self.conn.transaction()?;

        for delta in deltas {
            let existing: Option<(i64, bool)> = tx
                .query_row(
                    "SELECT id, icon_png IS NULL FROM apps WHERE exe_key = ?1",
                    params![delta.exe_key],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?)),
                )
                .optional()?;

            let (app_id, needs_icon) = match existing {
                Some((id, needs_icon)) => {
                    tx.execute(
                        "UPDATE apps
                         SET display_name = ?1, exe_path = ?2, last_seen_ts = ?3
                         WHERE id = ?4",
                        params![delta.display_name, delta.exe_path, now_ts, id],
                    )?;
                    (id, needs_icon)
                }
                None => {
                    tx.execute(
                        "INSERT INTO apps
                             (exe_key, display_name, exe_path, first_seen_ts, last_seen_ts)
                         VALUES (?1, ?2, ?3, ?4, ?4)",
                        params![delta.exe_key, delta.display_name, delta.exe_path, now_ts],
                    )?;
                    (tx.last_insert_rowid(), true)
                }
            };

            if needs_icon && let Some(png) = icons.get_or_extract(&delta.exe_key, &delta.exe_path) {
                tx.execute(
                    "UPDATE apps SET icon_png = ?1 WHERE id = ?2",
                    params![png, app_id],
                )?;
            }

            tx.execute(
                "INSERT INTO usage_hourly
                     (app_id, bucket_ts, internet_rx, internet_tx, local_rx, local_tx, vpn_rx, vpn_tx)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(app_id, bucket_ts) DO UPDATE SET
                     internet_rx = internet_rx + excluded.internet_rx,
                     internet_tx = internet_tx + excluded.internet_tx,
                     local_rx    = local_rx + excluded.local_rx,
                     local_tx    = local_tx + excluded.local_tx,
                     vpn_rx      = vpn_rx + excluded.vpn_rx,
                     vpn_tx      = vpn_tx + excluded.vpn_tx",
                params![
                    app_id,
                    bucket_ts,
                    to_i64(delta.internet_rx),
                    to_i64(delta.internet_tx),
                    to_i64(delta.local_rx),
                    to_i64(delta.local_tx),
                    to_i64(delta.vpn_rx),
                    to_i64(delta.vpn_tx),
                ],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    /// Per-app usage totals for `range`, sorted by combined external (direct
    /// Internet + VPN-tunneled) bytes descending.
    pub fn query_app_usage(&self, range: TimeRange) -> Result<Vec<AppUsageRecord>, StorageError> {
        self.query_app_usage_at(range, Local::now())
    }

    fn query_app_usage_at(
        &self,
        range: TimeRange,
        now: DateTime<Local>,
    ) -> Result<Vec<AppUsageRecord>, StorageError> {
        let (start_ts, end_ts) = range.bounds(&now);
        let mut stmt = self.conn.prepare(
            "SELECT a.exe_key,
                    a.display_name,
                    a.exe_path,
                    a.icon_png IS NOT NULL,
                    SUM(u.internet_rx),
                    SUM(u.internet_tx),
                    SUM(u.local_rx),
                    SUM(u.local_tx),
                    SUM(u.vpn_rx),
                    SUM(u.vpn_tx)
             FROM apps a
             JOIN usage_hourly u ON u.app_id = a.id
             WHERE u.bucket_ts >= ?1 AND u.bucket_ts <= ?2
             GROUP BY a.id
             HAVING SUM(u.internet_rx) + SUM(u.internet_tx)
                    + SUM(u.local_rx) + SUM(u.local_tx)
                    + SUM(u.vpn_rx) + SUM(u.vpn_tx) > 0
             ORDER BY SUM(u.internet_rx) + SUM(u.internet_tx)
                      + SUM(u.vpn_rx) + SUM(u.vpn_tx) DESC,
                      SUM(u.local_rx) + SUM(u.local_tx) DESC,
                      a.display_name COLLATE NOCASE ASC,
                      a.exe_key ASC",
        )?;

        let rows = stmt.query_map(params![start_ts, end_ts], |row| {
            Ok(AppUsageRecord {
                exe_key: row.get(0)?,
                display_name: row.get(1)?,
                exe_path: row.get(2)?,
                has_icon: row.get(3)?,
                internet_rx: read_u64(row, 4)?,
                internet_tx: read_u64(row, 5)?,
                local_rx: read_u64(row, 6)?,
                local_tx: read_u64(row, 7)?,
                vpn_rx: read_u64(row, 8)?,
                vpn_tx: read_u64(row, 9)?,
            })
        })?;

        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    /// Hourly totals across all apps for `range`, ordered by `bucket_ts` ascending.
    pub fn query_timeline(&self, range: TimeRange) -> Result<Vec<TimelineBucket>, StorageError> {
        self.query_timeline_at(range, Local::now())
    }

    fn query_timeline_at(
        &self,
        range: TimeRange,
        now: DateTime<Local>,
    ) -> Result<Vec<TimelineBucket>, StorageError> {
        let (start_ts, end_ts) = range.bounds(&now);
        let mut stmt = self.conn.prepare(
            "SELECT bucket_ts,
                    SUM(internet_rx),
                    SUM(internet_tx),
                    SUM(local_rx),
                    SUM(local_tx),
                    SUM(vpn_rx),
                    SUM(vpn_tx)
             FROM usage_hourly
             WHERE bucket_ts >= ?1 AND bucket_ts <= ?2
             GROUP BY bucket_ts
             ORDER BY bucket_ts ASC",
        )?;

        let rows = stmt.query_map(params![start_ts, end_ts], |row| {
            Ok(TimelineBucket {
                bucket_ts: row.get(0)?,
                internet_rx: read_u64(row, 1)?,
                internet_tx: read_u64(row, 2)?,
                local_rx: read_u64(row, 3)?,
                local_tx: read_u64(row, 4)?,
                vpn_rx: read_u64(row, 5)?,
                vpn_tx: read_u64(row, 6)?,
            })
        })?;

        let mut buckets = Vec::new();
        for row in rows {
            buckets.push(row?);
        }
        Ok(buckets)
    }

    /// Return the cached PNG icon bytes for `exe_key`, if one has been stored.
    pub fn get_app_icon(&self, exe_key: &str) -> Result<Option<Vec<u8>>, StorageError> {
        let icon: Option<Option<Vec<u8>>> = self
            .conn
            .query_row(
                "SELECT icon_png FROM apps WHERE exe_key = ?1",
                params![exe_key],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?;
        Ok(icon.flatten())
    }
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(suffix);
    PathBuf::from(raw)
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn read_u64(row: &Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(index)?;
    Ok(u64::try_from(value).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregator::AppDelta;
    use crate::icons::IconCache;
    use chrono::{Local, TimeZone};
    use rusqlite::params;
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
                "netwatch-storage-{}-{}-{}",
                std::process::id(),
                label,
                n
            ));
            let _ = std::fs::remove_dir_all(&path);
            Self { path }
        }

        fn db_path(&self) -> PathBuf {
            self.path.join("nested").join("usage.db")
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn memory_store() -> HistoryStore {
        HistoryStore::open(":memory:").expect("in-memory store")
    }

    fn delta(
        key: &str,
        name: &str,
        internet_rx: u64,
        internet_tx: u64,
        local_rx: u64,
        local_tx: u64,
    ) -> AppDelta {
        delta_with_vpn(
            key,
            name,
            internet_rx,
            internet_tx,
            local_rx,
            local_tx,
            0,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn delta_with_vpn(
        key: &str,
        name: &str,
        internet_rx: u64,
        internet_tx: u64,
        local_rx: u64,
        local_tx: u64,
        vpn_rx: u64,
        vpn_tx: u64,
    ) -> AppDelta {
        AppDelta {
            exe_key: key.to_string(),
            display_name: name.to_string(),
            exe_path: key.to_string(),
            internet_rx,
            internet_tx,
            local_rx,
            local_tx,
            vpn_rx,
            vpn_tx,
        }
    }

    fn bucket(ts: i64, rx: u64) -> TimelineBucket {
        TimelineBucket {
            bucket_ts: ts,
            internet_rx: rx,
            internet_tx: 0,
            local_rx: 0,
            local_tx: 0,
            vpn_rx: 0,
            vpn_tx: 0,
        }
    }

    fn notepad_path() -> String {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        format!(r"{root}\System32\notepad.exe")
    }

    #[test]
    fn open_creates_missing_directories_schema_and_pragmas() {
        let guard = TempDirGuard::new("open");
        let db_path = guard.db_path();
        assert!(!db_path.exists());

        let store = HistoryStore::open(&db_path).expect("open database");
        assert!(db_path.is_file());
        assert!(db_path.parent().expect("parent").is_dir());

        let table_count: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name IN ('apps', 'usage_hourly')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 2);

        let index_count: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND name = 'idx_usage_hourly_bucket_ts'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index_count, 1);

        let journal: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal.to_ascii_lowercase(), "wal");

        // synchronous: 0 = OFF, 1 = NORMAL, 2 = FULL, 3 = EXTRA.
        let synchronous: i64 = store
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1);

        let foreign_keys: i64 = store
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }

    #[test]
    fn open_is_idempotent_on_an_existing_database() {
        let guard = TempDirGuard::new("reopen");
        let db_path = guard.db_path();

        let mut store = HistoryStore::open(&db_path).expect("first open");
        let mut icons = IconCache::new();
        store
            .flush_deltas(
                &[delta(r"c:\apps\app.exe", "app.exe", 123, 0, 0, 0)],
                &mut icons,
                1_700_000_100,
            )
            .unwrap();
        drop(store);

        let reopened = HistoryStore::open(&db_path).expect("second open");
        let records = reopened.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].internet_rx, 123);
    }

    #[test]
    fn open_in_memory_database_starts_empty() {
        let store = memory_store();
        let now = Local::now();
        assert!(
            store
                .query_app_usage_at(TimeRange::AllTime, now)
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .query_timeline_at(TimeRange::AllTime, now)
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.get_app_icon("missing").unwrap(), None);
    }

    #[test]
    fn hour_bucket_truncates_to_start_of_hour() {
        assert_eq!(hour_bucket(0), 0);
        assert_eq!(hour_bucket(3_599), 0);
        assert_eq!(hour_bucket(3_600), 3_600);
        assert_eq!(hour_bucket(1_700_000_100), 1_699_999_200);
    }

    #[test]
    fn flush_deltas_upserts_and_aggregates_within_the_same_hour_bucket() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let key = r"c:\apps\browser.exe";
        let t1 = 1_700_000_100;
        let t2 = t1 + 120;
        assert_eq!(hour_bucket(t1), hour_bucket(t2));

        store
            .flush_deltas(&[delta(key, "browser.exe", 100, 50, 10, 5)], &mut icons, t1)
            .unwrap();
        store
            .flush_deltas(&[delta(key, "browser.exe", 25, 5, 1, 0)], &mut icons, t2)
            .unwrap();

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(rec.exe_key, key);
        assert_eq!(rec.display_name, "browser.exe");
        assert_eq!(rec.exe_path, key);
        assert!(!rec.has_icon);
        assert_eq!(
            (rec.internet_rx, rec.internet_tx, rec.local_rx, rec.local_tx),
            (125, 55, 11, 5)
        );
        assert_eq!(rec.total_internet_bytes(), 180);
        assert_eq!(rec.total_local_bytes(), 16);

        let timeline = store.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(
            timeline,
            vec![TimelineBucket {
                bucket_ts: hour_bucket(t1),
                internet_rx: 125,
                internet_tx: 55,
                local_rx: 11,
                local_tx: 5,
                vpn_rx: 0,
                vpn_tx: 0,
            }]
        );

        // Multiple flushes into the same hour update a single row.
        let hourly_rows: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM usage_hourly", [], |row| row.get(0))
            .unwrap();
        assert_eq!(hourly_rows, 1);
        let app_rows: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM apps", [], |row| row.get(0))
            .unwrap();
        assert_eq!(app_rows, 1);

        // first_seen_ts is preserved and last_seen_ts advances.
        let (first_seen, last_seen): (i64, i64) = store
            .conn
            .query_row(
                "SELECT first_seen_ts, last_seen_ts FROM apps WHERE exe_key = ?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((first_seen, last_seen), (t1, t2));
    }

    #[test]
    fn flush_deltas_creates_separate_rows_for_different_hours() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let key = r"c:\apps\app.exe";
        let t1 = 1_700_000_100;
        let t2 = hour_bucket(t1) + 3_600 + 5;

        store
            .flush_deltas(&[delta(key, "app.exe", 100, 0, 0, 0)], &mut icons, t1)
            .unwrap();
        store
            .flush_deltas(&[delta(key, "app.exe", 200, 0, 0, 0)], &mut icons, t2)
            .unwrap();

        let timeline = store.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(
            timeline,
            vec![bucket(hour_bucket(t1), 100), bucket(hour_bucket(t2), 200)]
        );
        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records[0].internet_rx, 300);
    }

    #[test]
    fn flush_deltas_ignores_empty_batches() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        store.flush_deltas(&[], &mut icons, 1_700_000_100).unwrap();
        assert!(
            store
                .query_app_usage(TimeRange::AllTime)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn flush_deltas_accumulates_vpn_counters_and_queries_include_them() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let key = r"c:\apps\vpn.exe";
        let t1 = 1_700_000_100;
        let t2 = t1 + 120;

        store
            .flush_deltas(
                &[delta_with_vpn(key, "vpn.exe", 10, 2, 1, 1, 100, 20)],
                &mut icons,
                t1,
            )
            .unwrap();
        store
            .flush_deltas(
                &[delta_with_vpn(key, "vpn.exe", 5, 0, 0, 0, 50, 0)],
                &mut icons,
                t2,
            )
            .unwrap();

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(
            (
                rec.internet_rx,
                rec.internet_tx,
                rec.local_rx,
                rec.local_tx,
                rec.vpn_rx,
                rec.vpn_tx
            ),
            (15, 2, 1, 1, 150, 20)
        );
        assert_eq!(rec.total_internet_bytes(), 17);
        assert_eq!(rec.total_vpn_bytes(), 170);
        assert_eq!(rec.total_external_bytes(), 187);

        let timeline = store.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(
            timeline,
            vec![TimelineBucket {
                bucket_ts: hour_bucket(t1),
                internet_rx: 15,
                internet_tx: 2,
                local_rx: 1,
                local_tx: 1,
                vpn_rx: 150,
                vpn_tx: 20,
            }]
        );
        assert_eq!(timeline[0].total_vpn_bytes(), 170);
        assert_eq!(timeline[0].total_external_bytes(), 187);
    }

    #[test]
    fn query_app_usage_sorts_by_combined_direct_and_vpn_bytes_descending() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let t = 1_700_000_500;

        let deltas = [
            // Direct-only app: 110 external bytes.
            delta_with_vpn(r"c:\apps\direct.exe", "direct.exe", 100, 10, 0, 0, 0, 0),
            // Mostly VPN app: 300 external bytes.
            delta_with_vpn(r"c:\apps\tunnel.exe", "tunnel.exe", 50, 0, 0, 0, 200, 50),
            // Local-heavy app with only 20 external bytes.
            delta_with_vpn(
                r"c:\apps\local.exe",
                "local.exe",
                10,
                10,
                9_000,
                9_000,
                0,
                0,
            ),
        ];
        store.flush_deltas(&deltas, &mut icons, t).unwrap();

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        let names: Vec<&str> = records.iter().map(|r| r.display_name.as_str()).collect();
        assert_eq!(names, vec!["tunnel.exe", "direct.exe", "local.exe"]);
    }

    #[test]
    fn open_migrates_v1_0_0_database_without_losing_rows() {
        let guard = TempDirGuard::new("migrate");
        let db_path = guard.db_path();
        fs::create_dir_all(db_path.parent().unwrap()).unwrap();

        // Build a v1.0.0 schema database by hand: no vpn_rx/vpn_tx columns.
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE apps (
                     id            INTEGER PRIMARY KEY AUTOINCREMENT,
                     exe_key       TEXT NOT NULL UNIQUE,
                     display_name  TEXT NOT NULL,
                     exe_path      TEXT NOT NULL,
                     icon_png      BLOB,
                     first_seen_ts INTEGER NOT NULL,
                     last_seen_ts  INTEGER NOT NULL
                 );
                 CREATE TABLE usage_hourly (
                     app_id      INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
                     bucket_ts   INTEGER NOT NULL,
                     internet_rx INTEGER NOT NULL DEFAULT 0,
                     internet_tx INTEGER NOT NULL DEFAULT 0,
                     local_rx    INTEGER NOT NULL DEFAULT 0,
                     local_tx    INTEGER NOT NULL DEFAULT 0,
                     PRIMARY KEY (app_id, bucket_ts)
                 );
                 CREATE INDEX idx_usage_hourly_bucket_ts ON usage_hourly(bucket_ts);
                 INSERT INTO apps (exe_key, display_name, exe_path, first_seen_ts, last_seen_ts)
                 VALUES ('c:\\apps\\old.exe', 'old.exe', 'c:\\apps\\old.exe', 100, 100);
                 INSERT INTO usage_hourly
                     (app_id, bucket_ts, internet_rx, internet_tx, local_rx, local_tx)
                 VALUES (1, 1699999200, 100, 20, 5, 2);",
            )
            .unwrap();
        }

        let mut store = HistoryStore::open(&db_path).expect("open v1.0.0 database");
        let mut stmt = store
            .conn
            .prepare("PRAGMA table_info(usage_hourly)")
            .unwrap();
        let columns: Vec<(String, bool, Option<String>)> = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(3)? != 0,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        drop(stmt);
        for expected in [
            "internet_rx",
            "internet_tx",
            "local_rx",
            "local_tx",
            "vpn_rx",
            "vpn_tx",
        ] {
            assert!(
                columns.iter().any(|(name, _, _)| name == expected),
                "missing migrated column {expected}"
            );
        }
        for (name, not_null, default) in &columns {
            if name == "vpn_rx" || name == "vpn_tx" {
                assert!(*not_null, "{name} must be NOT NULL");
                assert_eq!(default.as_deref(), Some("0"), "{name} default");
            }
        }

        // Existing v1.0.0 rows survive untouched and read as zero VPN bytes.
        let old = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(
            (
                old[0].internet_rx,
                old[0].internet_tx,
                old[0].local_rx,
                old[0].local_tx
            ),
            (100, 20, 5, 2)
        );
        assert_eq!((old[0].vpn_rx, old[0].vpn_tx), (0, 0));

        // New VPN deltas accumulate into the existing row/bucket.
        let mut icons = IconCache::new();
        store
            .flush_deltas(
                &[delta_with_vpn(
                    r"c:\apps\old.exe",
                    "old.exe",
                    1,
                    1,
                    0,
                    0,
                    40,
                    4,
                )],
                &mut icons,
                1_699_999_300,
            )
            .unwrap();
        let updated = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(
            (
                updated[0].internet_rx,
                updated[0].internet_tx,
                updated[0].vpn_rx,
                updated[0].vpn_tx
            ),
            (101, 21, 40, 4)
        );
        let timeline = store.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(timeline.len(), 1);
        assert_eq!((timeline[0].vpn_rx, timeline[0].vpn_tx), (40, 4));
        drop(store);

        // Reopening an already-migrated database is idempotent.
        let reopened = HistoryStore::open(&db_path).expect("reopen migrated database");
        let again = reopened.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(again, updated);
    }

    #[test]
    fn query_app_usage_sorts_by_total_internet_bytes_descending() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let t = 1_700_000_500;

        let deltas = [
            // a: 110 Internet bytes but a huge local transfer.
            delta(r"c:\apps\a.exe", "a.exe", 100, 10, 9_000, 9_000),
            // b: 150 Internet bytes.
            delta(r"c:\apps\b.exe", "b.exe", 50, 100, 0, 0),
            // c: 120 Internet bytes.
            delta(r"c:\apps\c.exe", "c.exe", 60, 60, 0, 0),
        ];
        store.flush_deltas(&deltas, &mut icons, t).unwrap();

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        let names: Vec<&str> = records.iter().map(|r| r.display_name.as_str()).collect();
        assert_eq!(names, vec!["b.exe", "c.exe", "a.exe"]);
    }

    #[test]
    fn query_app_usage_reports_icon_presence_and_get_app_icon_returns_png() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let t = 1_700_000_500;
        let key_with_icon = r"c:\apps\withicon.exe";
        let key_without_icon = r"c:\apps\noicon.exe";
        let deltas = [
            delta(key_with_icon, "withicon.exe", 10, 0, 0, 0),
            delta(key_without_icon, "noicon.exe", 5, 0, 0, 0),
        ];
        store.flush_deltas(&deltas, &mut icons, t).unwrap();

        let png = b"\x89PNG\r\n\x1a\nfake-icon-bytes".to_vec();
        store
            .conn
            .execute(
                "UPDATE apps SET icon_png = ?1 WHERE exe_key = ?2",
                params![png, key_with_icon],
            )
            .unwrap();

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 2);
        let with_icon = records.iter().find(|r| r.exe_key == key_with_icon).unwrap();
        let without_icon = records
            .iter()
            .find(|r| r.exe_key == key_without_icon)
            .unwrap();
        assert!(with_icon.has_icon);
        assert!(!without_icon.has_icon);

        assert_eq!(store.get_app_icon(key_with_icon).unwrap(), Some(png));
        assert_eq!(store.get_app_icon(key_without_icon).unwrap(), None);
        assert_eq!(store.get_app_icon("missing").unwrap(), None);
    }

    #[test]
    fn lazy_icon_extraction_persists_png_only_for_apps_without_an_icon() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let path = notepad_path();
        assert!(
            std::path::Path::new(&path).is_file(),
            "expected {path} to exist"
        );
        let key = path.to_lowercase();
        let t = 1_700_000_500;

        // Newly seen app with a real executable path gets its icon extracted lazily.
        store
            .flush_deltas(&[delta(&key, "notepad.exe", 10, 0, 0, 0)], &mut icons, t)
            .unwrap();
        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        assert!(records[0].has_icon);
        let icon = store
            .get_app_icon(&key)
            .unwrap()
            .expect("persisted icon PNG");
        assert_eq!(&icon[..8], b"\x89PNG\r\n\x1a\n");

        // An existing icon is never overwritten or re-extracted on later flushes.
        store
            .conn
            .execute(
                "UPDATE apps SET icon_png = ?1 WHERE exe_key = ?2",
                params![&b"custom-icon"[..], &key],
            )
            .unwrap();
        let mut fresh_icons = IconCache::new();
        store
            .flush_deltas(
                &[delta(&key, "notepad.exe", 20, 0, 0, 0)],
                &mut fresh_icons,
                t + 60,
            )
            .unwrap();
        assert_eq!(
            store.get_app_icon(&key).unwrap().as_deref(),
            Some(&b"custom-icon"[..])
        );
        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records[0].internet_rx, 30);
    }

    #[test]
    fn time_range_queries_filter_by_local_day_boundaries() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let now = Local
            .with_ymd_and_hms(2026, 6, 15, 14, 30, 0)
            .single()
            .expect("valid local test time");
        let now_ts = now.timestamp();

        // 14:30 local minus two hours is always earlier today, in every timezone.
        let t_today = hour_bucket(now_ts) - 2 * 3_600;
        let t_yesterday = t_today - 86_400;
        let t_3d = t_today - 3 * 86_400;
        let t_15d = t_today - 15 * 86_400;
        let t_40d = t_today - 40 * 86_400;
        let key = r"c:\apps\app.exe";

        // The byte count identifies which bucket a record came from.
        for (ts, rx) in [
            (t_40d, 16),
            (t_15d, 8),
            (t_3d, 4),
            (t_yesterday, 2),
            (t_today, 1),
        ] {
            store
                .flush_deltas(&[delta(key, "app.exe", rx, 0, 0, 0)], &mut icons, ts)
                .unwrap();
        }

        let usage = |range| store.query_app_usage_at(range, now).unwrap();
        let timeline = |range| store.query_timeline_at(range, now).unwrap();

        // Today: only today's bucket (yesterday excluded).
        let today = usage(TimeRange::Today);
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].internet_rx, 1);
        assert_eq!(timeline(TimeRange::Today), vec![bucket(t_today, 1)]);

        // Last7Days: today, yesterday and 3 days ago.
        let week = usage(TimeRange::Last7Days);
        assert_eq!(week.len(), 1);
        assert_eq!(week[0].internet_rx, 1 + 2 + 4);
        assert_eq!(
            timeline(TimeRange::Last7Days),
            vec![bucket(t_3d, 4), bucket(t_yesterday, 2), bucket(t_today, 1)]
        );

        // Last30Days: adds 15 days ago.
        let month = usage(TimeRange::Last30Days);
        assert_eq!(month[0].internet_rx, 1 + 2 + 4 + 8);
        assert_eq!(
            timeline(TimeRange::Last30Days),
            vec![
                bucket(t_15d, 8),
                bucket(t_3d, 4),
                bucket(t_yesterday, 2),
                bucket(t_today, 1)
            ]
        );

        // AllTime: includes everything.
        let all = usage(TimeRange::AllTime);
        assert_eq!(all[0].internet_rx, 1 + 2 + 4 + 8 + 16);
        assert_eq!(
            timeline(TimeRange::AllTime),
            vec![
                bucket(t_40d, 16),
                bucket(t_15d, 8),
                bucket(t_3d, 4),
                bucket(t_yesterday, 2),
                bucket(t_today, 1)
            ]
        );

        // Custom bounds are inclusive on both ends.
        let custom = TimeRange::Custom {
            start_ts: t_3d,
            end_ts: t_yesterday,
        };
        let custom_usage = usage(custom);
        assert_eq!(custom_usage.len(), 1);
        assert_eq!(custom_usage[0].internet_rx, 4 + 2);
        assert_eq!(
            timeline(custom),
            vec![bucket(t_3d, 4), bucket(t_yesterday, 2)]
        );

        let empty = TimeRange::Custom {
            start_ts: t_3d + 1,
            end_ts: t_yesterday - 1,
        };
        assert!(usage(empty).is_empty());
        assert!(timeline(empty).is_empty());
    }

    #[test]
    fn timeline_sums_all_apps_in_the_same_bucket() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        let t = 1_700_000_100;
        let deltas = [
            delta(r"c:\apps\a.exe", "a.exe", 100, 10, 1, 2),
            delta(r"c:\apps\b.exe", "b.exe", 200, 20, 3, 4),
        ];
        store.flush_deltas(&deltas, &mut icons, t).unwrap();

        let timeline = store.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(
            timeline,
            vec![TimelineBucket {
                bucket_ts: hour_bucket(t),
                internet_rx: 300,
                internet_tx: 30,
                local_rx: 4,
                local_tx: 6,
                vpn_rx: 0,
                vpn_tx: 0,
            }]
        );
        assert_eq!(timeline[0].total_internet_bytes(), 330);
        assert_eq!(timeline[0].total_local_bytes(), 10);

        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        let names: Vec<&str> = records.iter().map(|r| r.display_name.as_str()).collect();
        assert_eq!(names, vec!["b.exe", "a.exe"]);
    }

    #[test]
    fn db_path_returns_the_opened_path_and_size_sums_db_wal_and_shm() {
        let guard = TempDirGuard::new("size");
        let db_path = guard.db_path();
        let mut store = HistoryStore::open(&db_path).expect("open database");
        let mut icons = IconCache::new();

        store
            .flush_deltas(
                &[delta(r"c:\apps\app.exe", "app.exe", 100, 50, 0, 0)],
                &mut icons,
                1_700_000_100,
            )
            .unwrap();

        assert_eq!(store.db_path(), db_path.as_path());

        // WAL mode keeps the -wal and -shm sidecar files alongside the main db.
        let sidecars = [
            db_path.clone(),
            sidecar_path(&db_path, "-wal"),
            sidecar_path(&db_path, "-shm"),
        ];
        let expected: u64 = sidecars
            .iter()
            .filter_map(|path| fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum();
        assert!(expected > 0, "database files should have a nonzero size");
        assert_eq!(store.db_file_size_bytes(), expected);

        // An in-memory database has no files on disk.
        let memory = HistoryStore::open(":memory:").expect("memory database");
        assert_eq!(memory.db_path(), Path::new(":memory:"));
        assert_eq!(memory.db_file_size_bytes(), 0);
    }

    #[test]
    fn clear_history_removes_everything_and_reclaims_disk_space() {
        let guard = TempDirGuard::new("clear");
        let db_path = guard.db_path();
        let mut store = HistoryStore::open(&db_path).expect("open database");
        let mut icons = IconCache::new();

        let key_a = r"c:\apps\a.exe";
        let key_b = r"c:\apps\b.exe";
        store
            .flush_deltas(
                &[
                    delta(key_a, "a.exe", 100, 10, 5, 1),
                    delta(key_b, "b.exe", 200, 20, 0, 0),
                ],
                &mut icons,
                1_700_000_100,
            )
            .unwrap();
        // Give the rows a large icon payload so clearing has real space to reclaim.
        store
            .conn
            .execute("UPDATE apps SET icon_png = zeroblob(250000)", [])
            .unwrap();
        assert_eq!(store.query_app_usage(TimeRange::AllTime).unwrap().len(), 2);
        assert_eq!(store.query_timeline(TimeRange::AllTime).unwrap().len(), 1);
        let before = store.db_file_size_bytes();
        assert!(before > 400_000, "expected a large database, got {before}");

        store.clear_history().expect("clear history");

        assert!(
            store
                .query_app_usage(TimeRange::AllTime)
                .unwrap()
                .is_empty()
        );
        assert!(store.query_timeline(TimeRange::AllTime).unwrap().is_empty());
        assert_eq!(store.get_app_icon(key_a).unwrap(), None);
        assert_eq!(store.get_app_icon(key_b).unwrap(), None);
        for table in ["apps", "usage_hourly"] {
            let rows: i64 = store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(rows, 0, "{table} should be empty after clear_history");
        }

        let after = store.db_file_size_bytes();
        assert!(
            after < before,
            "expected VACUUM to reclaim space: before={before}, after={after}"
        );
        assert!(
            after < before / 2,
            "expected a substantial reduction: before={before}, after={after}"
        );

        // Clearing an already empty store stays harmless, and new data can be recorded.
        store.clear_history().expect("second clear");
        store
            .flush_deltas(
                &[delta(key_a, "a.exe", 7, 0, 0, 0)],
                &mut icons,
                1_700_000_300,
            )
            .unwrap();
        let records = store.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].internet_rx, 7);
    }

    #[test]
    fn clear_history_works_on_an_in_memory_database() {
        let mut store = memory_store();
        let mut icons = IconCache::new();
        store
            .flush_deltas(
                &[delta(r"c:\apps\app.exe", "app.exe", 10, 0, 0, 0)],
                &mut icons,
                1_700_000_100,
            )
            .unwrap();
        store.clear_history().expect("clear in-memory history");
        assert!(
            store
                .query_app_usage(TimeRange::AllTime)
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.db_file_size_bytes(), 0);
    }

    #[test]
    fn default_db_path_lives_under_localappdata() {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            let path = default_db_path();
            assert!(path.starts_with(PathBuf::from(local)));
            assert!(path.ends_with(std::path::Path::new("NetWatch").join("usage.db")));
        }
    }
}

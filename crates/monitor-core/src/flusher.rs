//! Background flusher thread that periodically persists drained deltas to SQLite.

use crate::aggregator::TrafficAggregator;
use crate::icons::IconCache;
use crate::storage::{HistoryStore, StorageError};
use chrono::Utc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Clamp so a zero/invalid interval cannot spin the flusher thread.
const MIN_FLUSH_INTERVAL: Duration = Duration::from_millis(10);

/// Owns the background flusher thread and its shutdown signal.
///
/// Dropping the flusher signals the thread, performs one final flush of pending
/// deltas and joins the thread.
pub(crate) struct Flusher {
    shutdown_tx: Option<Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl Flusher {
    /// Spawn the flusher thread. It owns `store` (and therefore its own SQLite
    /// connection) and periodically drains `aggregator` into it.
    pub(crate) fn spawn(
        aggregator: Arc<TrafficAggregator>,
        store: HistoryStore,
        flush_interval: Duration,
    ) -> std::io::Result<Self> {
        let (shutdown_tx, shutdown_rx) = mpsc::channel();
        let interval = flush_interval.max(MIN_FLUSH_INTERVAL);
        let handle = thread::Builder::new()
            .name("netwatch-flusher".to_string())
            .spawn(move || flusher_loop(&aggregator, store, &shutdown_rx, interval))?;
        Ok(Self {
            shutdown_tx: Some(shutdown_tx),
            handle: Some(handle),
        })
    }

    /// Signal the thread, let it perform its final flush, and join it.
    pub(crate) fn shutdown(mut self) {
        self.signal_and_join();
    }

    fn signal_and_join(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            eprintln!("monitor-core: flusher thread panicked");
        }
    }
}

impl Drop for Flusher {
    fn drop(&mut self) {
        self.signal_and_join();
    }
}

fn flusher_loop(
    aggregator: &TrafficAggregator,
    mut store: HistoryStore,
    shutdown_rx: &Receiver<()>,
    interval: Duration,
) {
    let mut icons = IconCache::new();
    loop {
        match shutdown_rx.recv_timeout(interval) {
            // Explicit shutdown or a dropped sender: final flush, then exit.
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                flush_pending(aggregator, &mut store, &mut icons, "final");
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                flush_pending(aggregator, &mut store, &mut icons, "periodic");
            }
        }
    }
}

/// Drain pending deltas and persist them. On failure the deltas are put back so
/// the next flush can retry them without losing data.
fn flush_pending(
    aggregator: &TrafficAggregator,
    store: &mut HistoryStore,
    icons: &mut IconCache,
    label: &str,
) {
    let deltas = aggregator.drain_deltas();
    if deltas.is_empty() {
        return;
    }
    let now_ts = Utc::now().timestamp();
    if let Err(err) = store.flush_deltas(&deltas, icons, now_ts) {
        aggregator.restore_pending(&deltas);
        report_flush_error(label, &err);
    }
}

fn report_flush_error(label: &str, err: &StorageError) {
    eprintln!("monitor-core: {label} history flush failed (will retry): {err}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregator::{Direction, TrafficAggregator};
    use crate::filter::TrafficScope;
    use crate::process::ProcessMeta;
    use crate::storage::{HistoryStore, TimeRange};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    struct TempDb {
        path: PathBuf,
    }

    impl TempDb {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "netwatch-flusher-{}-{}-{}",
                std::process::id(),
                label,
                n
            ));
            let _ = std::fs::remove_dir_all(&dir);
            Self {
                path: dir.join("usage.db"),
            }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    fn meta(name: &str, path: &str) -> ProcessMeta {
        ProcessMeta {
            name: name.to_string(),
            exe_path: path.to_string(),
        }
    }

    #[test]
    fn shutdown_performs_a_final_flush_of_pending_deltas() {
        let db = TempDb::new("final");
        let store = HistoryStore::open(&db.path).expect("store");
        let aggregator = Arc::new(TrafficAggregator::new());
        let app = meta("browser.exe", r"c:\apps\browser.exe");

        let flusher =
            Flusher::spawn(Arc::clone(&aggregator), store, Duration::from_secs(15)).expect("spawn");
        aggregator.record(&app, TrafficScope::Internet, Direction::Receive, 1_000);
        aggregator.record(&app, TrafficScope::Internet, Direction::Send, 200);
        aggregator.record(&app, TrafficScope::Local, Direction::Receive, 50);
        aggregator.record(&app, TrafficScope::Local, Direction::Send, 10);

        // Shutting down long before the 15s interval must still persist everything.
        flusher.shutdown();

        let verify = HistoryStore::open(&db.path).expect("verify store");
        let records = verify.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(rec.exe_key, r"c:\apps\browser.exe");
        assert_eq!(rec.display_name, "browser.exe");
        assert_eq!(
            (rec.internet_rx, rec.internet_tx, rec.local_rx, rec.local_tx),
            (1_000, 200, 50, 10)
        );

        let timeline = verify.query_timeline(TimeRange::AllTime).unwrap();
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline[0].total_internet_bytes(), 1_200);
        assert_eq!(timeline[0].total_local_bytes(), 60);
    }

    #[test]
    fn shutdown_with_no_traffic_is_a_clean_noop() {
        let db = TempDb::new("empty");
        let store = HistoryStore::open(&db.path).expect("store");
        let aggregator = Arc::new(TrafficAggregator::new());

        let flusher = Flusher::spawn(Arc::clone(&aggregator), store, Duration::from_millis(20))
            .expect("spawn");
        std::thread::sleep(Duration::from_millis(60));
        flusher.shutdown();

        let verify = HistoryStore::open(&db.path).expect("verify store");
        assert!(
            verify
                .query_app_usage(TimeRange::AllTime)
                .unwrap()
                .is_empty()
        );
        assert!(
            verify
                .query_timeline(TimeRange::AllTime)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn periodic_flushes_write_deltas_and_final_flush_adds_the_rest() {
        let db = TempDb::new("periodic");
        let store = HistoryStore::open(&db.path).expect("store");
        let aggregator = Arc::new(TrafficAggregator::new());
        let app = meta("chat.exe", r"c:\apps\chat.exe");

        let flusher = Flusher::spawn(Arc::clone(&aggregator), store, Duration::from_millis(20))
            .expect("spawn");
        aggregator.record(&app, TrafficScope::Internet, Direction::Receive, 100);

        // Wait for the periodic flush to observe the first delta.
        let verify = HistoryStore::open(&db.path).expect("verify store");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut observed = 0u64;
        while Instant::now() < deadline {
            let records = verify.query_app_usage(TimeRange::AllTime).unwrap();
            observed = records.first().map(|r| r.internet_rx).unwrap_or(0);
            if observed == 100 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            observed, 100,
            "periodic flush did not persist the first delta in time"
        );

        // More traffic arrives; shutdown must flush whatever is still pending.
        aggregator.record(&app, TrafficScope::Internet, Direction::Receive, 250);
        aggregator.record(&app, TrafficScope::Internet, Direction::Send, 25);
        flusher.shutdown();

        let records = verify.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!((records[0].internet_rx, records[0].internet_tx), (350, 25));

        // Totals across all buckets (the test can straddle an hour boundary).
        let timeline = verify.query_timeline(TimeRange::AllTime).unwrap();
        assert!(!timeline.is_empty());
        let total_rx: u64 = timeline.iter().map(|b| b.internet_rx).sum();
        let total_tx: u64 = timeline.iter().map(|b| b.internet_tx).sum();
        assert_eq!((total_rx, total_tx), (350, 25));
    }

    #[test]
    fn flusher_groups_multiple_apps_and_flushes_are_additive() {
        let db = TempDb::new("multi");
        let store = HistoryStore::open(&db.path).expect("store");
        let aggregator = Arc::new(TrafficAggregator::new());
        let a = meta("a.exe", r"c:\apps\a.exe");
        let b = meta("b.exe", r"c:\apps\b.exe");

        let flusher = Flusher::spawn(Arc::clone(&aggregator), store, Duration::from_millis(20))
            .expect("spawn");
        aggregator.record(&a, TrafficScope::Internet, Direction::Receive, 10);
        aggregator.record(&b, TrafficScope::Local, Direction::Send, 20);

        let verify = HistoryStore::open(&db.path).expect("verify store");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let records = verify.query_app_usage(TimeRange::AllTime).unwrap();
            if records.len() == 2 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "periodic flush did not persist both apps in time"
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        // A later flush for the same apps must accumulate, not replace.
        aggregator.record(&a, TrafficScope::Internet, Direction::Receive, 5);
        aggregator.record(&b, TrafficScope::Local, Direction::Send, 7);
        flusher.shutdown();

        let records = verify.query_app_usage(TimeRange::AllTime).unwrap();
        assert_eq!(records.len(), 2);
        let a_rec = records
            .iter()
            .find(|r| r.exe_key == r"c:\apps\a.exe")
            .unwrap();
        let b_rec = records
            .iter()
            .find(|r| r.exe_key == r"c:\apps\b.exe")
            .unwrap();
        assert_eq!(a_rec.internet_rx, 15);
        assert_eq!(b_rec.local_tx, 27);
    }
}

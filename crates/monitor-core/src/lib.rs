//! Per-application network usage monitor for Windows, built on ETW.
//!
//! Traffic is accumulated live per executable, persisted to SQLite in hourly
//! buckets by a background flusher, and queryable through [`HistoryStore`]
//! without Administrator privileges.

pub mod adapters;
mod aggregator;
mod etw;
pub mod filter;
mod flusher;
mod icons;
mod process;
mod storage;

use ferrisetw::trace::UserTrace;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub use adapters::{AdapterTracker, VpnAdapterSnapshot, is_vpn_adapter};
pub use aggregator::AppTrafficSnapshot;
pub use filter::{TrafficScope, classify, classify_with_vpn};
pub use icons::extract_icon_png;
pub use storage::{
    AppUsageRecord, HistoryStore, StorageError, TimeRange, TimelineBucket, default_db_path,
};

use adapters::AdapterRefresher;
use aggregator::TrafficAggregator;
use flusher::Flusher;
use process::ProcessResolver;

/// Configuration for [`NetworkMonitor::start_with_config`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorConfig {
    /// SQLite database file for usage history. `:memory:` is allowed.
    pub db_path: PathBuf,
    /// How often pending traffic deltas are flushed to SQLite.
    pub flush_interval: Duration,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            db_path: default_db_path(),
            flush_interval: Duration::from_secs(15),
        }
    }
}

/// Errors returned by [`NetworkMonitor`] startup.
#[derive(Debug, thiserror::Error)]
pub enum MonitorError {
    /// The ETW trace session could not be started (usually missing Administrator rights).
    #[error("failed to start ETW network trace: {0}")]
    Trace(#[from] ferrisetw::trace::TraceError),
    /// The process resolver could not be initialized.
    #[error("failed to initialize process resolver: {0}")]
    ProcessResolver(#[from] sysinfo::Error),
    /// The history database could not be opened or initialized.
    #[error("failed to open history database: {0}")]
    Storage(#[from] StorageError),
    /// The background flusher thread could not be spawned.
    #[error("failed to start history flusher thread: {0}")]
    FlusherThread(std::io::Error),
    /// The background VPN adapter refresher thread could not be spawned.
    #[error("failed to start VPN adapter refresher thread: {0}")]
    AdapterThread(std::io::Error),
}

/// Live per-application network usage monitor backed by an ETW real-time session.
///
/// Traffic is accumulated in memory for snapshots and periodically persisted to
/// SQLite by a background flusher. Dropping the monitor (or calling
/// [`NetworkMonitor::stop`]) stops the ETW session, performs one final flush of
/// pending deltas, and joins the flusher thread.
pub struct NetworkMonitor {
    trace: Option<UserTrace>,
    aggregator: Arc<TrafficAggregator>,
    flusher: Option<Flusher>,
    adapters: Arc<AdapterTracker>,
    adapter_refresher: Option<AdapterRefresher>,
}

impl NetworkMonitor {
    /// Start capturing per-process network traffic with persisted history using
    /// [`MonitorConfig::default`].
    pub fn start() -> Result<Self, MonitorError> {
        Self::start_with_config(MonitorConfig::default())
    }

    /// Start capturing per-process network traffic with an explicit configuration.
    ///
    /// Requires an elevated (Administrator) token or membership in the Performance
    /// Log Users group. Any stale ETW session with the same name is stopped first.
    pub fn start_with_config(config: MonitorConfig) -> Result<Self, MonitorError> {
        let store = HistoryStore::open(&config.db_path)?;
        let aggregator = Arc::new(TrafficAggregator::new());
        let resolver = Arc::new(ProcessResolver::new()?);
        let adapters = Arc::new(AdapterTracker::new());
        let trace =
            etw::start_network_trace(Arc::clone(&aggregator), resolver, Arc::clone(&adapters))?;

        let adapter_refresher = match AdapterRefresher::spawn(Arc::clone(&adapters)) {
            Ok(refresher) => refresher,
            Err(err) => {
                if let Err(stop_err) = trace.stop() {
                    eprintln!("monitor-core: failed to stop ETW session cleanly: {stop_err}");
                }
                return Err(MonitorError::AdapterThread(err));
            }
        };

        let flusher = match Flusher::spawn(Arc::clone(&aggregator), store, config.flush_interval) {
            Ok(flusher) => flusher,
            Err(err) => {
                if let Err(stop_err) = trace.stop() {
                    eprintln!("monitor-core: failed to stop ETW session cleanly: {stop_err}");
                }
                adapter_refresher.shutdown();
                return Err(MonitorError::FlusherThread(err));
            }
        };

        Ok(Self {
            trace: Some(trace),
            aggregator,
            flusher: Some(flusher),
            adapters,
            adapter_refresher: Some(adapter_refresher),
        })
    }

    /// Take a snapshot of per-app counters and interval speeds, sorted by
    /// combined external speed (direct Internet + VPN, receive + send), then by
    /// combined external bytes, then by path.
    pub fn snapshot(&self) -> Vec<AppTrafficSnapshot> {
        self.aggregator.snapshot()
    }

    /// Friendly names of currently active VPN adapters detected on this machine.
    pub fn vpn_adapters(&self) -> Vec<String> {
        self.adapters.adapter_names()
    }

    /// Stop the ETW session, flush any remaining traffic deltas to SQLite, and
    /// join the background threads before returning. Calling this more than once is safe.
    pub fn stop(&mut self) {
        if let Some(trace) = self.trace.take()
            && let Err(err) = trace.stop()
        {
            eprintln!("monitor-core: failed to stop ETW session cleanly: {err}");
        }
        if let Some(refresher) = self.adapter_refresher.take() {
            refresher.shutdown();
        }
        // Shutting the flusher down triggers its final flush and joins the thread.
        if let Some(flusher) = self.flusher.take() {
            flusher.shutdown();
        }
    }
}

impl Drop for NetworkMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    #[test]
    fn monitor_config_default_targets_netwatch_db_and_15s_flush() {
        let config = MonitorConfig::default();
        assert_eq!(config.flush_interval, Duration::from_secs(15));
        assert!(
            config
                .db_path
                .ends_with(Path::new("NetWatch").join("usage.db"))
        );
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            assert!(config.db_path.starts_with(PathBuf::from(local)));
        }
    }

    #[test]
    fn start_with_config_reports_storage_errors_before_touching_etw() {
        // A regular file cannot act as the database's parent directory, so
        // opening the store fails regardless of elevation.
        let blocker =
            std::env::temp_dir().join(format!("netwatch-lib-test-{}-blocker", std::process::id()));
        let _ = std::fs::remove_file(&blocker);
        std::fs::write(&blocker, b"not a directory").expect("write blocker file");

        let config = MonitorConfig {
            db_path: blocker.join("usage.db"),
            flush_interval: Duration::from_secs(15),
        };
        let result = NetworkMonitor::start_with_config(config);
        let _ = std::fs::remove_file(&blocker);

        match result {
            Err(MonitorError::Storage(StorageError::CreateDir { .. })) => {}
            Err(other) => panic!("expected storage CreateDir error, got {other:?}"),
            Ok(_) => panic!("expected startup to fail"),
        }
    }
}

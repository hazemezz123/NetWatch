//! Shared application state, background ticker bookkeeping, and speed math.

use crate::dto::{AppStatusDto, AppTrafficSnapshotDto, SpeedPoint};
use monitor_core::{AppTrafficSnapshot, HistoryStore, NetworkMonitor};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;

/// How many 1-second samples the live chart keeps (60-second rolling window).
pub(crate) const MAX_SPEED_POINTS: usize = 60;

/// Owns a background ticker thread and its stop signal.
pub(crate) struct TickerHandle {
    stop_tx: Sender<()>,
    join: JoinHandle<()>,
}

impl TickerHandle {
    pub(crate) fn new(stop_tx: Sender<()>, join: JoinHandle<()>) -> Self {
        Self { stop_tx, join }
    }

    /// Signal the thread and wait for it to exit.
    pub(crate) fn stop(self) {
        let _ = self.stop_tx.send(());
        if self.join.join().is_err() {
            eprintln!("netwatch-ui: background ticker thread panicked");
        }
    }
}

/// State managed by Tauri and shared with commands, the ticker, and tray handlers.
pub(crate) struct AppState {
    /// Live ETW monitor, or `None` when running in History-only mode.
    pub(crate) monitor: Mutex<Option<NetworkMonitor>>,
    /// Friendly reason live capture is unavailable.
    pub(crate) live_error: Mutex<Option<String>>,
    /// SQLite history connection used by the IPC commands (separate from the
    /// monitor's own flusher connection).
    pub(crate) history: Mutex<HistoryStore>,
    /// Rolling window of the most recent speed samples.
    pub(crate) speed_ring: Mutex<VecDeque<SpeedPoint>>,
    /// Set once the user chooses Quit so `ExitRequested` is allowed through.
    pub(crate) quitting: AtomicBool,
    /// Whether live capture was active before an update handoff, so a failed
    /// install can restart background capture when the exit is aborted.
    pub(crate) resume_live_after_update: AtomicBool,
    /// Running ticker thread handle, if live capture is active.
    pub(crate) ticker: Mutex<Option<TickerHandle>>,
}

/// Lock a mutex, recovering the guard if a previous holder panicked.
///
/// None of the critical sections here can leave data in an invalid state, and
/// recovering keeps IPC commands responsive instead of cascading panics.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub(crate) fn new(
        history: HistoryStore,
        monitor: Option<NetworkMonitor>,
        live_error: Option<String>,
    ) -> Self {
        Self {
            monitor: Mutex::new(monitor),
            live_error: Mutex::new(live_error),
            history: Mutex::new(history),
            speed_ring: Mutex::new(VecDeque::with_capacity(MAX_SPEED_POINTS)),
            quitting: AtomicBool::new(false),
            resume_live_after_update: AtomicBool::new(false),
            ticker: Mutex::new(None),
        }
    }

    pub(crate) fn set_ticker(&self, handle: TickerHandle) {
        if let Some(previous) = lock(&self.ticker).replace(handle) {
            previous.stop();
        }
    }

    /// Push one sample, keeping only the latest [`MAX_SPEED_POINTS`].
    pub(crate) fn record_speed_point(&self, point: SpeedPoint) {
        let mut ring = lock(&self.speed_ring);
        while ring.len() >= MAX_SPEED_POINTS {
            ring.pop_front();
        }
        ring.push_back(point);
    }

    pub(crate) fn speed_history(&self) -> Vec<SpeedPoint> {
        lock(&self.speed_ring).iter().copied().collect()
    }

    pub(crate) fn status(&self) -> AppStatusDto {
        let (is_live, vpn_adapters) = {
            let guard = lock(&self.monitor);
            match guard.as_ref() {
                Some(monitor) => (true, monitor.vpn_adapters()),
                None => (false, Vec::new()),
            }
        };
        AppStatusDto {
            is_live,
            live_error: lock(&self.live_error).clone(),
            speed_history: self.speed_history(),
            vpn_active: !vpn_adapters.is_empty(),
            vpn_adapters,
        }
    }

    /// Whether VPN adapters are active plus their friendly names.
    pub(crate) fn vpn_status(&self) -> (bool, Vec<String>) {
        let adapters = {
            let guard = lock(&self.monitor);
            guard
                .as_ref()
                .map(NetworkMonitor::vpn_adapters)
                .unwrap_or_default()
        };
        let active = !adapters.is_empty();
        (active, adapters)
    }

    /// One consistent snapshot of live per-app counters, or empty when not live.
    pub(crate) fn raw_snapshot(&self) -> Vec<AppTrafficSnapshot> {
        let guard = lock(&self.monitor);
        guard
            .as_ref()
            .map(|monitor| monitor.snapshot())
            .unwrap_or_default()
    }

    pub(crate) fn live_snapshot(&self) -> Vec<AppTrafficSnapshotDto> {
        self.raw_snapshot()
            .iter()
            .map(AppTrafficSnapshotDto::from)
            .collect()
    }

    /// Stop the ticker thread and the live monitor, performing the monitor's
    /// final SQLite flush and ETW cleanup. Safe to call more than once.
    /// Returns whether live capture was active before this call.
    pub(crate) fn stop_background(&self) -> bool {
        let ticker = lock(&self.ticker).take();
        if let Some(ticker) = ticker {
            ticker.stop();
        }
        let monitor = lock(&self.monitor).take();
        let was_live = monitor.is_some();
        if let Some(mut monitor) = monitor {
            monitor.stop();
        }
        was_live
    }

    /// Begin an update handoff: allow `ExitRequested` through, stop the ticker
    /// and network monitor so SQLite flushes and ETW cleans up, and remember
    /// whether live capture must be restarted if installation fails.
    pub(crate) fn prepare_for_update(&self) -> bool {
        self.quitting.store(true, Ordering::SeqCst);
        let was_live = self.stop_background();
        self.resume_live_after_update
            .fetch_or(was_live, Ordering::SeqCst);
        was_live
    }

    /// Roll back an update handoff when installation fails before closing.
    /// Returns whether live capture should be restarted.
    pub(crate) fn abort_update_exit(&self) -> bool {
        self.quitting.store(false, Ordering::SeqCst);
        self.resume_live_after_update.swap(false, Ordering::SeqCst)
    }
}

/// Converts successive live snapshots into chart speed points.
///
/// Internet speeds come from the aggregator's per-tick calculations. Local
/// byte counters have no speed field in `AppTrafficSnapshot`, so their rates
/// are derived from the change in cumulative local bytes between ticks.
pub(crate) struct TickAccumulator {
    prev_local_rx: Option<u64>,
    prev_local_tx: Option<u64>,
    prev_ts: Option<i64>,
}

impl TickAccumulator {
    pub(crate) fn new() -> Self {
        Self {
            prev_local_rx: None,
            prev_local_tx: None,
            prev_ts: None,
        }
    }

    pub(crate) fn next_point(
        &mut self,
        snapshots: &[AppTrafficSnapshot],
        now_ts: i64,
    ) -> SpeedPoint {
        let mut internet_rx_bps = 0.0_f64;
        let mut internet_tx_bps = 0.0_f64;
        let mut local_rx_total = 0u64;
        let mut local_tx_total = 0u64;

        for snap in snapshots {
            internet_rx_bps += snap.rx_speed_bps.max(0.0);
            internet_tx_bps += snap.tx_speed_bps.max(0.0);
            local_rx_total = local_rx_total.saturating_add(snap.local_rx_bytes);
            local_tx_total = local_tx_total.saturating_add(snap.local_tx_bytes);
        }

        let elapsed = self
            .prev_ts
            .map(|prev| (now_ts - prev).max(1) as f64)
            .unwrap_or(1.0);
        let local_rx_bps = self
            .prev_local_rx
            .map(|prev| local_rx_total.saturating_sub(prev) as f64 / elapsed)
            .unwrap_or(0.0);
        let local_tx_bps = self
            .prev_local_tx
            .map(|prev| local_tx_total.saturating_sub(prev) as f64 / elapsed)
            .unwrap_or(0.0);

        self.prev_local_rx = Some(local_rx_total);
        self.prev_local_tx = Some(local_tx_total);
        self.prev_ts = Some(now_ts);

        SpeedPoint {
            ts: now_ts,
            internet_rx_bps,
            internet_tx_bps,
            local_rx_bps,
            local_tx_bps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::SpeedPoint;
    use monitor_core::{AppTrafficSnapshot, HistoryStore};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn memory_history() -> HistoryStore {
        HistoryStore::open(":memory:").expect("in-memory history store")
    }

    fn point(ts: i64) -> SpeedPoint {
        SpeedPoint {
            ts,
            internet_rx_bps: ts as f64,
            internet_tx_bps: 0.0,
            local_rx_bps: 0.0,
            local_tx_bps: 0.0,
        }
    }

    fn snap(rx_speed: f64, tx_speed: f64, local_rx: u64, local_tx: u64) -> AppTrafficSnapshot {
        AppTrafficSnapshot {
            app_name: "app.exe".to_string(),
            exe_path: r"c:\apps\app.exe".to_string(),
            internet_rx_bytes: 0,
            internet_tx_bytes: 0,
            local_rx_bytes: local_rx,
            local_tx_bytes: local_tx,
            vpn_rx_bytes: 0,
            vpn_tx_bytes: 0,
            rx_speed_bps: rx_speed,
            tx_speed_bps: tx_speed,
            vpn_rx_speed_bps: 0.0,
            vpn_tx_speed_bps: 0.0,
        }
    }

    #[test]
    fn state_without_monitor_reports_history_only_status() {
        let reason = "Live capture requires running NetWatch as Administrator.";
        let state = AppState::new(memory_history(), None, Some(reason.to_string()));

        let status = state.status();
        assert!(!status.is_live);
        assert_eq!(status.live_error.as_deref(), Some(reason));
        assert!(status.speed_history.is_empty());
        assert!(!status.vpn_active);
        assert!(status.vpn_adapters.is_empty());
        assert_eq!(state.vpn_status(), (false, Vec::new()));
        assert!(state.live_snapshot().is_empty());
        assert!(!state.quitting.load(Ordering::SeqCst));
    }

    #[test]
    fn tick_accumulator_sums_only_direct_internet_speeds_not_vpn() {
        let mut acc = TickAccumulator::new();
        let mut with_vpn = snap(100.0, 20.0, 0, 0);
        with_vpn.internet_rx_bytes = 100;
        with_vpn.vpn_rx_bytes = 500;
        with_vpn.vpn_rx_speed_bps = 400.0;
        with_vpn.vpn_tx_speed_bps = 50.0;

        let point = acc.next_point(&[with_vpn], 1_000);
        assert_eq!(point.internet_rx_bps, 100.0);
        assert_eq!(point.internet_tx_bps, 20.0);
        assert_eq!(point.local_rx_bps, 0.0);
        assert_eq!(point.local_tx_bps, 0.0);
    }

    #[test]
    fn speed_ring_keeps_only_the_latest_60_points_in_order() {
        let state = AppState::new(memory_history(), None, None);
        for ts in 0..65 {
            state.record_speed_point(point(ts));
        }

        let history = state.speed_history();
        assert_eq!(history.len(), MAX_SPEED_POINTS);
        assert_eq!(MAX_SPEED_POINTS, 60);
        assert_eq!(history.first().map(|p| p.ts), Some(5));
        assert_eq!(history.last().map(|p| p.ts), Some(64));
        assert!(history.windows(2).all(|w| w[0].ts < w[1].ts));
    }

    #[test]
    fn tick_accumulator_sums_speeds_and_derives_local_bps_from_byte_deltas() {
        let mut acc = TickAccumulator::new();

        // First sample has no previous local totals, so local bps is zero.
        let first = acc.next_point(
            &[snap(100.0, 20.0, 1_000, 500), snap(50.0, 10.0, 300, 100)],
            1_000,
        );
        assert_eq!(
            first,
            SpeedPoint {
                ts: 1_000,
                internet_rx_bps: 150.0,
                internet_tx_bps: 30.0,
                local_rx_bps: 0.0,
                local_tx_bps: 0.0,
            }
        );

        // One second later: local bytes grew by 650 rx / 250 tx.
        let second = acc.next_point(
            &[snap(200.0, 40.0, 1_600, 700), snap(100.0, 20.0, 350, 150)],
            1_001,
        );
        assert_eq!(
            second,
            SpeedPoint {
                ts: 1_001,
                internet_rx_bps: 300.0,
                internet_tx_bps: 60.0,
                local_rx_bps: 650.0,
                local_tx_bps: 250.0,
            }
        );

        // Same totals two seconds later: no new local bytes, so zero local bps.
        let third = acc.next_point(
            &[snap(0.0, 0.0, 1_600, 700), snap(0.0, 0.0, 350, 150)],
            1_003,
        );
        assert_eq!(third.ts, 1_003);
        assert_eq!(third.internet_rx_bps, 0.0);
        assert_eq!(third.local_rx_bps, 0.0);
        assert_eq!(third.local_tx_bps, 0.0);

        // A counter decrease (e.g. a reset session) saturates at zero.
        let fourth = acc.next_point(&[snap(1.0, 1.0, 10, 5)], 1_004);
        assert_eq!(fourth.local_rx_bps, 0.0);
        assert_eq!(fourth.local_tx_bps, 0.0);
        assert_eq!(fourth.internet_rx_bps, 1.0);
        assert_eq!(fourth.internet_tx_bps, 1.0);
    }

    #[test]
    fn stop_background_signals_and_joins_the_ticker_then_stops() {
        let state = AppState::new(memory_history(), None, None);
        let (tx, rx) = mpsc::channel::<()>();
        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_in_thread = Arc::clone(&stopped);
        let join = thread::spawn(move || {
            // Wait for the stop signal with a safety timeout so a failure cannot hang the suite.
            let _ = rx.recv_timeout(Duration::from_secs(5));
            stopped_in_thread.store(true, Ordering::SeqCst);
        });
        state.set_ticker(TickerHandle::new(tx, join));

        state.stop_background();

        assert!(stopped.load(Ordering::SeqCst), "ticker thread did not stop");
        assert!(lock(&state.ticker).is_none());
        // Calling cleanup again is harmless.
        state.stop_background();
    }

    #[test]
    fn prepare_for_update_stops_capture_and_abort_rolls_back_the_handoff() {
        let state = AppState::new(memory_history(), None, None);
        let (tx, rx) = mpsc::channel::<()>();
        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_in_thread = Arc::clone(&stopped);
        let join = thread::spawn(move || {
            let _ = rx.recv_timeout(Duration::from_secs(5));
            stopped_in_thread.store(true, Ordering::SeqCst);
        });
        state.set_ticker(TickerHandle::new(tx, join));

        assert!(!state.prepare_for_update());
        assert!(state.quitting.load(Ordering::SeqCst));
        assert!(stopped.load(Ordering::SeqCst), "ticker thread did not stop");
        assert!(lock(&state.ticker).is_none());
        assert!(!state.resume_live_after_update.load(Ordering::SeqCst));

        // Simulate that live capture was active when the handoff began.
        state.resume_live_after_update.store(true, Ordering::SeqCst);

        assert!(state.abort_update_exit());
        assert!(!state.quitting.load(Ordering::SeqCst));
        assert!(!state.resume_live_after_update.load(Ordering::SeqCst));

        // A second abort without a new handoff does not request a restart.
        assert!(!state.abort_update_exit());
        assert!(!state.quitting.load(Ordering::SeqCst));
    }
}

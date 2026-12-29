//! Thread-safe per-application traffic counters and snapshot/speed calculation.

use crate::filter::TrafficScope;
use crate::process::ProcessMeta;
use dashmap::DashMap;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Direction of a network transfer, from the local machine's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// Data sent by the local process (upload / tx).
    Send,
    /// Data received by the local process (download / rx).
    Receive,
}

/// A point-in-time view of one application's traffic.
#[derive(Debug, Clone, PartialEq)]
pub struct AppTrafficSnapshot {
    /// Display name (process executable name, or a fallback label).
    pub app_name: String,
    /// Normalized (lowercase) executable path used as the grouping key.
    pub exe_path: String,
    /// Cumulative Internet bytes received.
    pub internet_rx_bytes: u64,
    /// Cumulative Internet bytes sent.
    pub internet_tx_bytes: u64,
    /// Cumulative local/LAN bytes received.
    pub local_rx_bytes: u64,
    /// Cumulative local/LAN bytes sent.
    pub local_tx_bytes: u64,
    /// Cumulative VPN-tunneled bytes received.
    pub vpn_rx_bytes: u64,
    /// Cumulative VPN-tunneled bytes sent.
    pub vpn_tx_bytes: u64,
    /// Internet download speed over the last snapshot interval, in bytes per second.
    pub rx_speed_bps: f64,
    /// Internet upload speed over the last snapshot interval, in bytes per second.
    pub tx_speed_bps: f64,
    /// VPN-tunneled download speed over the last snapshot interval, in bytes per second.
    pub vpn_rx_speed_bps: f64,
    /// VPN-tunneled upload speed over the last snapshot interval, in bytes per second.
    pub vpn_tx_speed_bps: f64,
}

impl AppTrafficSnapshot {
    /// Cumulative Internet bytes in both directions.
    pub fn total_internet_bytes(&self) -> u64 {
        self.internet_rx_bytes
            .saturating_add(self.internet_tx_bytes)
    }

    /// Cumulative local/LAN bytes in both directions.
    pub fn total_local_bytes(&self) -> u64 {
        self.local_rx_bytes.saturating_add(self.local_tx_bytes)
    }

    /// Cumulative VPN-tunneled bytes in both directions.
    pub fn total_vpn_bytes(&self) -> u64 {
        self.vpn_rx_bytes.saturating_add(self.vpn_tx_bytes)
    }

    /// Cumulative external (direct Internet + VPN-tunneled) bytes.
    pub fn total_external_bytes(&self) -> u64 {
        self.total_internet_bytes()
            .saturating_add(self.total_vpn_bytes())
    }

    /// Combined Internet speed over the last interval, in bytes per second.
    pub fn total_internet_speed_bps(&self) -> f64 {
        self.rx_speed_bps + self.tx_speed_bps
    }

    /// Combined VPN-tunneled speed over the last interval, in bytes per second.
    pub fn total_vpn_speed_bps(&self) -> f64 {
        self.vpn_rx_speed_bps + self.vpn_tx_speed_bps
    }

    /// Combined external (direct Internet + VPN-tunneled) speed over the last
    /// interval, in bytes per second.
    pub fn total_external_speed_bps(&self) -> f64 {
        self.total_internet_speed_bps() + self.total_vpn_speed_bps()
    }
}

/// Unflushed traffic deltas for one application, grouped by normalized exe key.
///
/// Produced by [`TrafficAggregator::drain_deltas`] and persisted to SQLite by the
/// background flusher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppDelta {
    pub(crate) exe_key: String,
    pub(crate) display_name: String,
    pub(crate) exe_path: String,
    pub(crate) internet_rx: u64,
    pub(crate) internet_tx: u64,
    pub(crate) local_rx: u64,
    pub(crate) local_tx: u64,
    pub(crate) vpn_rx: u64,
    pub(crate) vpn_tx: u64,
}

impl AppDelta {
    fn is_empty(&self) -> bool {
        self.internet_rx == 0
            && self.internet_tx == 0
            && self.local_rx == 0
            && self.local_tx == 0
            && self.vpn_rx == 0
            && self.vpn_tx == 0
    }
}

struct AppCounters {
    app_name: String,
    internet_rx: AtomicU64,
    internet_tx: AtomicU64,
    local_rx: AtomicU64,
    local_tx: AtomicU64,
    vpn_rx: AtomicU64,
    vpn_tx: AtomicU64,
    // Pending deltas since the last drain; reset by `drain_deltas` for persistence.
    pending_internet_rx: AtomicU64,
    pending_internet_tx: AtomicU64,
    pending_local_rx: AtomicU64,
    pending_local_tx: AtomicU64,
    pending_vpn_rx: AtomicU64,
    pending_vpn_tx: AtomicU64,
}

impl AppCounters {
    fn new(app_name: String) -> Self {
        Self {
            app_name,
            internet_rx: AtomicU64::new(0),
            internet_tx: AtomicU64::new(0),
            local_rx: AtomicU64::new(0),
            local_tx: AtomicU64::new(0),
            vpn_rx: AtomicU64::new(0),
            vpn_tx: AtomicU64::new(0),
            pending_internet_rx: AtomicU64::new(0),
            pending_internet_tx: AtomicU64::new(0),
            pending_local_rx: AtomicU64::new(0),
            pending_local_tx: AtomicU64::new(0),
            pending_vpn_rx: AtomicU64::new(0),
            pending_vpn_tx: AtomicU64::new(0),
        }
    }
}

struct TickState {
    at: Instant,
    /// Cumulative (internet_rx, internet_tx, vpn_rx, vpn_tx) per app at the
    /// previous snapshot.
    prev: HashMap<String, (u64, u64, u64, u64)>,
}

/// Accumulates traffic per executable path and derives interval speeds.
pub(crate) struct TrafficAggregator {
    apps: DashMap<String, AppCounters>,
    tick: Mutex<TickState>,
}

impl TrafficAggregator {
    pub(crate) fn new() -> Self {
        Self::with_start(Instant::now())
    }

    fn with_start(at: Instant) -> Self {
        Self {
            apps: DashMap::new(),
            tick: Mutex::new(TickState {
                at,
                prev: HashMap::new(),
            }),
        }
    }

    /// Record a transfer for `meta`, grouped by normalized executable path.
    pub(crate) fn record(
        &self,
        meta: &ProcessMeta,
        scope: TrafficScope,
        direction: Direction,
        bytes: u64,
    ) {
        if bytes == 0 {
            return;
        }
        let key = meta.exe_path.to_lowercase();
        let entry = self
            .apps
            .entry(key)
            .or_insert_with(|| AppCounters::new(meta.name.clone()));
        let (counter, pending) = match (scope, direction) {
            (TrafficScope::Internet, Direction::Receive) => {
                (&entry.internet_rx, &entry.pending_internet_rx)
            }
            (TrafficScope::Internet, Direction::Send) => {
                (&entry.internet_tx, &entry.pending_internet_tx)
            }
            (TrafficScope::Local, Direction::Receive) => (&entry.local_rx, &entry.pending_local_rx),
            (TrafficScope::Local, Direction::Send) => (&entry.local_tx, &entry.pending_local_tx),
            (TrafficScope::Tunneled, Direction::Receive) => (&entry.vpn_rx, &entry.pending_vpn_rx),
            (TrafficScope::Tunneled, Direction::Send) => (&entry.vpn_tx, &entry.pending_vpn_tx),
        };
        counter.fetch_add(bytes, Ordering::Relaxed);
        pending.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Atomically take and reset all pending (unflushed) per-app deltas.
    ///
    /// Live session totals used by [`TrafficAggregator::snapshot`] are not reset.
    /// Each counter is swapped with `0`, so a concurrent [`Self::record`] is
    /// either included in this drain or left pending for the next one.
    pub(crate) fn drain_deltas(&self) -> Vec<AppDelta> {
        let mut deltas = Vec::new();
        for entry in self.apps.iter() {
            let delta = AppDelta {
                exe_key: entry.key().clone(),
                display_name: entry.app_name.clone(),
                exe_path: entry.key().clone(),
                internet_rx: entry.pending_internet_rx.swap(0, Ordering::Relaxed),
                internet_tx: entry.pending_internet_tx.swap(0, Ordering::Relaxed),
                local_rx: entry.pending_local_rx.swap(0, Ordering::Relaxed),
                local_tx: entry.pending_local_tx.swap(0, Ordering::Relaxed),
                vpn_rx: entry.pending_vpn_rx.swap(0, Ordering::Relaxed),
                vpn_tx: entry.pending_vpn_tx.swap(0, Ordering::Relaxed),
            };
            if !delta.is_empty() {
                deltas.push(delta);
            }
        }
        deltas.sort_by(|a, b| a.exe_key.cmp(&b.exe_key));
        deltas
    }

    /// Put drained deltas back into the pending counters, e.g. after a failed flush.
    ///
    /// Live session totals are left untouched so bytes are never double-counted.
    pub(crate) fn restore_pending(&self, deltas: &[AppDelta]) {
        for delta in deltas {
            let entry = self
                .apps
                .entry(delta.exe_key.clone())
                .or_insert_with(|| AppCounters::new(delta.display_name.clone()));
            entry
                .pending_internet_rx
                .fetch_add(delta.internet_rx, Ordering::Relaxed);
            entry
                .pending_internet_tx
                .fetch_add(delta.internet_tx, Ordering::Relaxed);
            entry
                .pending_local_rx
                .fetch_add(delta.local_rx, Ordering::Relaxed);
            entry
                .pending_local_tx
                .fetch_add(delta.local_tx, Ordering::Relaxed);
            entry
                .pending_vpn_rx
                .fetch_add(delta.vpn_rx, Ordering::Relaxed);
            entry
                .pending_vpn_tx
                .fetch_add(delta.vpn_tx, Ordering::Relaxed);
        }
    }

    /// Take a snapshot at the current time.
    pub(crate) fn snapshot(&self) -> Vec<AppTrafficSnapshot> {
        self.snapshot_at(Instant::now())
    }

    fn snapshot_at(&self, now: Instant) -> Vec<AppTrafficSnapshot> {
        let mut tick = self.tick.lock().unwrap_or_else(|e| e.into_inner());
        let elapsed = now.saturating_duration_since(tick.at).as_secs_f64();
        let mut next_prev = HashMap::with_capacity(self.apps.len());
        let mut snapshots = Vec::with_capacity(self.apps.len());

        for entry in self.apps.iter() {
            let key = entry.key().clone();
            let rx = entry.internet_rx.load(Ordering::Relaxed);
            let tx = entry.internet_tx.load(Ordering::Relaxed);
            let vpn_rx = entry.vpn_rx.load(Ordering::Relaxed);
            let vpn_tx = entry.vpn_tx.load(Ordering::Relaxed);
            let (prev_rx, prev_tx, prev_vpn_rx, prev_vpn_tx) =
                tick.prev.get(&key).copied().unwrap_or((0, 0, 0, 0));
            let (rx_speed, tx_speed, vpn_rx_speed, vpn_tx_speed) = if elapsed > 0.0 {
                (
                    rx.saturating_sub(prev_rx) as f64 / elapsed,
                    tx.saturating_sub(prev_tx) as f64 / elapsed,
                    vpn_rx.saturating_sub(prev_vpn_rx) as f64 / elapsed,
                    vpn_tx.saturating_sub(prev_vpn_tx) as f64 / elapsed,
                )
            } else {
                (0.0, 0.0, 0.0, 0.0)
            };

            next_prev.insert(key.clone(), (rx, tx, vpn_rx, vpn_tx));
            snapshots.push(AppTrafficSnapshot {
                app_name: entry.app_name.clone(),
                exe_path: key,
                internet_rx_bytes: rx,
                internet_tx_bytes: tx,
                local_rx_bytes: entry.local_rx.load(Ordering::Relaxed),
                local_tx_bytes: entry.local_tx.load(Ordering::Relaxed),
                vpn_rx_bytes: vpn_rx,
                vpn_tx_bytes: vpn_tx,
                rx_speed_bps: rx_speed,
                tx_speed_bps: tx_speed,
                vpn_rx_speed_bps: vpn_rx_speed,
                vpn_tx_speed_bps: vpn_tx_speed,
            });
        }

        tick.at = now;
        tick.prev = next_prev;
        drop(tick);

        snapshots.sort_by(|a, b| {
            b.total_external_speed_bps()
                .total_cmp(&a.total_external_speed_bps())
                .then_with(|| b.total_external_bytes().cmp(&a.total_external_bytes()))
                .then_with(|| a.exe_path.cmp(&b.exe_path))
        });
        snapshots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn meta(name: &str, path: &str) -> ProcessMeta {
        ProcessMeta {
            name: name.to_string(),
            exe_path: path.to_string(),
        }
    }

    fn keys(snapshots: &[AppTrafficSnapshot]) -> Vec<&str> {
        snapshots.iter().map(|s| s.exe_path.as_str()).collect()
    }

    #[test]
    fn record_accumulates_internet_and_local_bytes_separately() {
        let agg = TrafficAggregator::new();
        let p = meta("chrome.exe", r"c:\program files\chrome\chrome.exe");

        agg.record(&p, TrafficScope::Internet, Direction::Receive, 1000);
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 500);
        agg.record(&p, TrafficScope::Internet, Direction::Send, 200);
        agg.record(&p, TrafficScope::Local, Direction::Receive, 300);
        agg.record(&p, TrafficScope::Local, Direction::Send, 50);

        let snapshots = agg.snapshot();
        assert_eq!(snapshots.len(), 1);
        let s = &snapshots[0];
        assert_eq!(s.app_name, "chrome.exe");
        assert_eq!(s.exe_path, r"c:\program files\chrome\chrome.exe");
        assert_eq!(s.internet_rx_bytes, 1500);
        assert_eq!(s.internet_tx_bytes, 200);
        assert_eq!(s.local_rx_bytes, 300);
        assert_eq!(s.local_tx_bytes, 50);
    }

    #[test]
    fn processes_sharing_an_exe_path_are_grouped_case_insensitively() {
        let agg = TrafficAggregator::new();
        let first = meta("chrome.exe", r"C:\Program Files\Google\Chrome\chrome.exe");
        let second = meta("chrome.exe", r"c:\program files\google\chrome\chrome.exe");

        agg.record(&first, TrafficScope::Internet, Direction::Receive, 100);
        agg.record(&second, TrafficScope::Internet, Direction::Receive, 250);

        let snapshots = agg.snapshot();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(
            snapshots[0].exe_path,
            r"c:\program files\google\chrome\chrome.exe"
        );
        assert_eq!(snapshots[0].app_name, "chrome.exe");
        assert_eq!(snapshots[0].internet_rx_bytes, 350);
    }

    #[test]
    fn zero_byte_records_do_not_create_entries() {
        let agg = TrafficAggregator::new();
        let p = meta("idle.exe", r"c:\apps\idle.exe");
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 0);
        assert!(agg.snapshot().is_empty());
    }

    #[test]
    fn snapshot_reports_speeds_over_the_last_tick_interval() {
        let t0 = Instant::now();
        let agg = TrafficAggregator::with_start(t0);
        let p = meta("app.exe", r"c:\apps\app.exe");

        agg.record(&p, TrafficScope::Internet, Direction::Receive, 1000);
        agg.record(&p, TrafficScope::Internet, Direction::Send, 400);
        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(2));
        assert_eq!(snapshots[0].rx_speed_bps, 500.0);
        assert_eq!(snapshots[0].tx_speed_bps, 200.0);

        // Second interval: only 300 more received bytes over 1 second.
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 300);
        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(3));
        assert_eq!(snapshots[0].rx_speed_bps, 300.0);
        assert_eq!(snapshots[0].tx_speed_bps, 0.0);
        assert_eq!(snapshots[0].internet_rx_bytes, 1300);
        assert_eq!(snapshots[0].total_internet_bytes(), 1700);
    }

    #[test]
    fn local_traffic_does_not_inflate_internet_speed() {
        let t0 = Instant::now();
        let agg = TrafficAggregator::with_start(t0);
        let p = meta("nas.exe", r"c:\apps\nas.exe");

        agg.record(&p, TrafficScope::Local, Direction::Receive, 10_000);
        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(snapshots[0].rx_speed_bps, 0.0);
        assert_eq!(snapshots[0].total_local_bytes(), 10_000);
    }

    #[test]
    fn snapshot_sorts_by_active_internet_speed_then_total_internet_bytes() {
        let t0 = Instant::now();
        let agg = TrafficAggregator::with_start(t0);
        let a = meta("a.exe", r"c:\apps\a.exe");
        let b = meta("b.exe", r"c:\apps\b.exe");
        let c = meta("c.exe", r"c:\apps\c.exe");

        // Active speed is receive + send: a = 400 B/s, b = 350 B/s, c = 5000 B/s.
        agg.record(&a, TrafficScope::Internet, Direction::Receive, 300);
        agg.record(&a, TrafficScope::Internet, Direction::Send, 100);
        agg.record(&b, TrafficScope::Internet, Direction::Receive, 350);
        agg.record(&c, TrafficScope::Internet, Direction::Receive, 5000);

        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(
            keys(&snapshots),
            vec![r"c:\apps\c.exe", r"c:\apps\a.exe", r"c:\apps\b.exe"]
        );

        // Equal speeds (200 B/s each) in the second tick: higher total Internet bytes first.
        for p in [&a, &b, &c] {
            agg.record(p, TrafficScope::Internet, Direction::Receive, 200);
        }
        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(2));
        assert_eq!(
            keys(&snapshots),
            vec![r"c:\apps\c.exe", r"c:\apps\a.exe", r"c:\apps\b.exe"]
        );
    }

    #[test]
    fn record_accumulates_tunneled_bytes_and_speeds_separately() {
        let t0 = Instant::now();
        let agg = TrafficAggregator::with_start(t0);
        let p = meta("chrome.exe", r"c:\apps\chrome.exe");

        agg.record(&p, TrafficScope::Tunneled, Direction::Receive, 1200);
        agg.record(&p, TrafficScope::Tunneled, Direction::Send, 300);
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 500);

        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(2));
        let s = &snapshots[0];
        assert_eq!(s.internet_rx_bytes, 500);
        assert_eq!(s.internet_tx_bytes, 0);
        assert_eq!(s.vpn_rx_bytes, 1200);
        assert_eq!(s.vpn_tx_bytes, 300);
        assert_eq!(s.vpn_rx_speed_bps, 600.0);
        assert_eq!(s.vpn_tx_speed_bps, 150.0);
        assert_eq!(s.total_vpn_bytes(), 1500);
        assert_eq!(s.total_external_bytes(), 2000);
        assert_eq!(s.total_vpn_speed_bps(), 750.0);
        assert_eq!(s.total_external_speed_bps(), 1000.0);
    }

    #[test]
    fn snapshot_sorts_by_combined_external_speed_then_combined_bytes_then_path() {
        let t0 = Instant::now();
        let agg = TrafficAggregator::with_start(t0);
        let x = meta("x.exe", r"c:\apps\x.exe");
        let y = meta("y.exe", r"c:\apps\y.exe");
        let z = meta("z.exe", r"c:\apps\z.exe");

        // y has slower direct traffic than x, but tunneled speed makes it faster overall.
        agg.record(&x, TrafficScope::Internet, Direction::Receive, 1000);
        agg.record(&y, TrafficScope::Internet, Direction::Receive, 100);
        agg.record(&y, TrafficScope::Tunneled, Direction::Receive, 1100);
        // Local-only apps never count toward external ordering.
        agg.record(&z, TrafficScope::Local, Direction::Receive, 999_999);

        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(
            keys(&snapshots),
            vec![r"c:\apps\y.exe", r"c:\apps\x.exe", r"c:\apps\z.exe"]
        );

        // Equal combined external speed (200 B/s) in the next tick: combined
        // external bytes put y ahead because its tunneled bytes count.
        for p in [&x, &y] {
            agg.record(p, TrafficScope::Internet, Direction::Receive, 200);
        }
        let snapshots = agg.snapshot_at(t0 + Duration::from_secs(2));
        assert_eq!(
            keys(&snapshots),
            vec![r"c:\apps\y.exe", r"c:\apps\x.exe", r"c:\apps\z.exe"]
        );

        // Exact ties fall back to the executable path.
        let tie_a = meta("tie.exe", r"c:\apps\a-tie.exe");
        let tie_b = meta("tie.exe", r"c:\apps\b-tie.exe");
        let t1 = Instant::now();
        let ties = TrafficAggregator::with_start(t1);
        ties.record(&tie_b, TrafficScope::Internet, Direction::Receive, 50);
        ties.record(&tie_a, TrafficScope::Internet, Direction::Receive, 50);
        let snapshots = ties.snapshot_at(t1 + Duration::from_secs(1));
        assert_eq!(
            keys(&snapshots),
            vec![r"c:\apps\a-tie.exe", r"c:\apps\b-tie.exe"]
        );
    }

    #[test]
    fn drain_and_restore_include_vpn_pending_counters() {
        let agg = TrafficAggregator::new();
        let p = meta("vpn.exe", r"c:\apps\vpn.exe");

        agg.record(&p, TrafficScope::Internet, Direction::Receive, 10);
        agg.record(&p, TrafficScope::Tunneled, Direction::Receive, 40);
        agg.record(&p, TrafficScope::Tunneled, Direction::Send, 20);

        let drained = agg.drain_deltas();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].internet_rx, 10);
        assert_eq!(drained[0].vpn_rx, 40);
        assert_eq!(drained[0].vpn_tx, 20);
        assert!(agg.drain_deltas().is_empty());

        agg.restore_pending(&drained);
        assert_eq!(agg.drain_deltas(), drained);
        assert!(agg.drain_deltas().is_empty());

        // Restoring pending bytes must not change live session totals.
        let snapshot = &agg.snapshot()[0];
        assert_eq!(snapshot.internet_rx_bytes, 10);
        assert_eq!(snapshot.vpn_rx_bytes, 40);
        assert_eq!(snapshot.vpn_tx_bytes, 20);
    }

    #[test]
    fn drain_deltas_returns_new_traffic_without_resetting_session_totals() {
        let agg = TrafficAggregator::new();
        let p = meta("chrome.exe", r"c:\apps\chrome.exe");

        agg.record(&p, TrafficScope::Internet, Direction::Receive, 100);
        agg.record(&p, TrafficScope::Internet, Direction::Send, 40);
        agg.record(&p, TrafficScope::Local, Direction::Receive, 30);
        agg.record(&p, TrafficScope::Local, Direction::Send, 10);

        let drained = agg.drain_deltas();
        assert_eq!(drained.len(), 1);
        assert_eq!(
            drained[0],
            AppDelta {
                exe_key: r"c:\apps\chrome.exe".to_string(),
                display_name: "chrome.exe".to_string(),
                exe_path: r"c:\apps\chrome.exe".to_string(),
                internet_rx: 100,
                internet_tx: 40,
                local_rx: 30,
                local_tx: 10,
                vpn_rx: 0,
                vpn_tx: 0,
            }
        );

        // Live session totals are untouched by draining.
        let snapshot = &agg.snapshot()[0];
        assert_eq!(snapshot.internet_rx_bytes, 100);
        assert_eq!(snapshot.local_tx_bytes, 10);

        // Nothing new has been recorded, so a second drain is empty.
        assert!(agg.drain_deltas().is_empty());

        // Only the new bytes appear in the next delta.
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 25);
        let drained = agg.drain_deltas();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].internet_rx, 25);
        assert_eq!(drained[0].internet_tx, 0);
        assert_eq!(drained[0].local_rx, 0);
        assert_eq!(drained[0].local_tx, 0);
        assert_eq!(agg.snapshot()[0].internet_rx_bytes, 125);
    }

    #[test]
    fn drain_deltas_groups_by_app_in_key_order() {
        let agg = TrafficAggregator::new();
        let b = meta("b.exe", r"c:\apps\b.exe");
        let a = meta("a.exe", r"c:\apps\a.exe");

        agg.record(&b, TrafficScope::Internet, Direction::Receive, 1);
        agg.record(&a, TrafficScope::Internet, Direction::Receive, 2);
        agg.record(&a, TrafficScope::Local, Direction::Send, 3);
        agg.record(&a, TrafficScope::Local, Direction::Send, 4);

        let drained = agg.drain_deltas();
        let keys: Vec<&str> = drained.iter().map(|d| d.exe_key.as_str()).collect();
        assert_eq!(keys, vec![r"c:\apps\a.exe", r"c:\apps\b.exe"]);
        assert_eq!(drained[0].local_tx, 7);
        assert_eq!(drained[0].internet_rx, 2);
        assert_eq!(drained[1].internet_rx, 1);
    }

    #[test]
    fn restore_pending_requeues_failed_deltas_without_changing_totals() {
        let agg = TrafficAggregator::new();
        let p = meta("app.exe", r"c:\apps\app.exe");
        agg.record(&p, TrafficScope::Internet, Direction::Receive, 100);
        agg.record(&p, TrafficScope::Internet, Direction::Send, 20);

        let drained = agg.drain_deltas();
        assert!(agg.drain_deltas().is_empty());

        agg.restore_pending(&drained);
        assert_eq!(agg.drain_deltas(), drained);
        assert!(agg.drain_deltas().is_empty());

        // Restoring pending bytes must not double-count the session totals.
        let snapshot = &agg.snapshot()[0];
        assert_eq!(snapshot.internet_rx_bytes, 100);
        assert_eq!(snapshot.internet_tx_bytes, 20);
    }
}

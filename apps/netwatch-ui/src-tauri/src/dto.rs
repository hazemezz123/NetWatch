//! JSON-serializable DTOs and argument helpers shared with the frontend.

use monitor_core::{AppTrafficSnapshot, AppUsageRecord, TimeRange, TimelineBucket};
use serde::{Deserialize, Serialize};

/// One second of aggregate traffic speeds, used for the rolling live chart.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpeedPoint {
    /// Unix timestamp in seconds.
    pub ts: i64,
    pub internet_rx_bps: f64,
    pub internet_tx_bps: f64,
    pub local_rx_bps: f64,
    pub local_tx_bps: f64,
}

/// Response for `get_app_status`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppStatusDto {
    /// True when live ETW capture is running.
    pub is_live: bool,
    /// Friendly explanation when live capture is unavailable.
    pub live_error: Option<String>,
    /// Rolling window of up to 60 recent speed samples.
    pub speed_history: Vec<SpeedPoint>,
    /// True when at least one active VPN adapter was detected.
    pub vpn_active: bool,
    /// Friendly names of active VPN adapters.
    pub vpn_adapters: Vec<String>,
}

/// Per-application live counters and speeds, mirroring `AppTrafficSnapshot`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppTrafficSnapshotDto {
    pub app_name: String,
    pub exe_path: String,
    pub internet_rx_bytes: u64,
    pub internet_tx_bytes: u64,
    pub local_rx_bytes: u64,
    pub local_tx_bytes: u64,
    pub vpn_rx_bytes: u64,
    pub vpn_tx_bytes: u64,
    pub rx_speed_bps: f64,
    pub tx_speed_bps: f64,
    pub vpn_rx_speed_bps: f64,
    pub vpn_tx_speed_bps: f64,
}

impl From<&AppTrafficSnapshot> for AppTrafficSnapshotDto {
    fn from(snapshot: &AppTrafficSnapshot) -> Self {
        Self {
            app_name: snapshot.app_name.clone(),
            exe_path: snapshot.exe_path.clone(),
            internet_rx_bytes: snapshot.internet_rx_bytes,
            internet_tx_bytes: snapshot.internet_tx_bytes,
            local_rx_bytes: snapshot.local_rx_bytes,
            local_tx_bytes: snapshot.local_tx_bytes,
            vpn_rx_bytes: snapshot.vpn_rx_bytes,
            vpn_tx_bytes: snapshot.vpn_tx_bytes,
            rx_speed_bps: snapshot.rx_speed_bps,
            tx_speed_bps: snapshot.tx_speed_bps,
            vpn_rx_speed_bps: snapshot.vpn_rx_speed_bps,
            vpn_tx_speed_bps: snapshot.vpn_tx_speed_bps,
        }
    }
}

/// Aggregated per-app usage for a history range.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppUsageRecordDto {
    pub exe_key: String,
    pub display_name: String,
    pub exe_path: String,
    pub has_icon: bool,
    pub internet_rx: u64,
    pub internet_tx: u64,
    pub local_rx: u64,
    pub local_tx: u64,
    pub vpn_rx: u64,
    pub vpn_tx: u64,
}

impl From<&AppUsageRecord> for AppUsageRecordDto {
    fn from(record: &AppUsageRecord) -> Self {
        Self {
            exe_key: record.exe_key.clone(),
            display_name: record.display_name.clone(),
            exe_path: record.exe_path.clone(),
            has_icon: record.has_icon,
            internet_rx: record.internet_rx,
            internet_tx: record.internet_tx,
            local_rx: record.local_rx,
            local_tx: record.local_tx,
            vpn_rx: record.vpn_rx,
            vpn_tx: record.vpn_tx,
        }
    }
}

/// Hourly totals across all apps, used for the history chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimelineBucketDto {
    pub bucket_ts: i64,
    pub internet_rx: u64,
    pub internet_tx: u64,
    pub local_rx: u64,
    pub local_tx: u64,
    pub vpn_rx: u64,
    pub vpn_tx: u64,
}

impl From<&TimelineBucket> for TimelineBucketDto {
    fn from(bucket: &TimelineBucket) -> Self {
        Self {
            bucket_ts: bucket.bucket_ts,
            internet_rx: bucket.internet_rx,
            internet_tx: bucket.internet_tx,
            local_rx: bucket.local_rx,
            local_tx: bucket.local_tx,
            vpn_rx: bucket.vpn_rx,
            vpn_tx: bucket.vpn_tx,
        }
    }
}

/// Response for `get_settings` (Settings modal in the frontend).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsDto {
    /// True when the elevated `NetWatchAutostart` logon task exists.
    pub autostart_enabled: bool,
    /// True when this process is running elevated as Administrator.
    pub is_admin: bool,
    /// Path of the SQLite history database (or `:memory:`).
    pub db_path: String,
    /// Combined on-disk size of the database and its WAL sidecars.
    pub db_size_bytes: u64,
}

/// Payload emitted on the `traffic-tick` event every second while live.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrafficTickPayload {
    pub apps: Vec<AppTrafficSnapshotDto>,
    pub point: SpeedPoint,
    /// True when at least one active VPN adapter was detected.
    pub vpn_active: bool,
    /// Friendly names of active VPN adapters.
    pub vpn_adapters: Vec<String>,
}

/// Map a `--history`-style range string to a `TimeRange`.
pub fn parse_history_range(range: &str) -> Result<TimeRange, String> {
    match range {
        "today" => Ok(TimeRange::Today),
        "7d" => Ok(TimeRange::Last7Days),
        "30d" => Ok(TimeRange::Last30Days),
        "all" => Ok(TimeRange::AllTime),
        other => Err(format!(
            "invalid history range '{other}': expected one of today, 7d, 30d, all"
        )),
    }
}

/// Turn a live-capture startup error into a human-friendly explanation.
pub fn friendly_live_error(err: &monitor_core::MonitorError) -> String {
    friendly_live_error_text(&err.to_string())
}

pub(crate) fn friendly_live_error_text(detail: &str) -> String {
    let lower = detail.to_ascii_lowercase();
    let permission_denied = [
        "access is denied",
        "access denied",
        "permission denied",
        "0x80070005",
        "os error 5)",
        "privilege",
        "administrator",
    ]
    .iter()
    .any(|needle| lower.contains(needle));

    if permission_denied {
        "Live capture requires running NetWatch as Administrator. Historical usage remains available."
            .to_string()
    } else {
        format!("Live capture is unavailable: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monitor_core::{AppTrafficSnapshot, AppUsageRecord, TimeRange, TimelineBucket};

    #[test]
    fn parse_history_range_maps_all_periods_and_rejects_unknown() {
        assert_eq!(parse_history_range("today"), Ok(TimeRange::Today));
        assert_eq!(parse_history_range("7d"), Ok(TimeRange::Last7Days));
        assert_eq!(parse_history_range("30d"), Ok(TimeRange::Last30Days));
        assert_eq!(parse_history_range("all"), Ok(TimeRange::AllTime));

        for bad in ["", "TODAY", "7days", "yesterday", " all"] {
            let err = parse_history_range(bad).expect_err("invalid range must be rejected");
            assert!(
                err.contains("invalid history range") && err.contains("today, 7d, 30d, all"),
                "unexpected error message: {err}"
            );
        }
    }

    #[test]
    fn live_snapshot_converts_to_dto_preserving_fields() {
        let snap = AppTrafficSnapshot {
            app_name: "chrome.exe".to_string(),
            exe_path: r"c:\apps\chrome.exe".to_string(),
            internet_rx_bytes: 100,
            internet_tx_bytes: 20,
            local_rx_bytes: 7,
            local_tx_bytes: 3,
            vpn_rx_bytes: 400,
            vpn_tx_bytes: 80,
            rx_speed_bps: 12.5,
            tx_speed_bps: 2.25,
            vpn_rx_speed_bps: 50.0,
            vpn_tx_speed_bps: 10.5,
        };
        assert_eq!(
            AppTrafficSnapshotDto::from(&snap),
            AppTrafficSnapshotDto {
                app_name: "chrome.exe".to_string(),
                exe_path: r"c:\apps\chrome.exe".to_string(),
                internet_rx_bytes: 100,
                internet_tx_bytes: 20,
                local_rx_bytes: 7,
                local_tx_bytes: 3,
                vpn_rx_bytes: 400,
                vpn_tx_bytes: 80,
                rx_speed_bps: 12.5,
                tx_speed_bps: 2.25,
                vpn_rx_speed_bps: 50.0,
                vpn_tx_speed_bps: 10.5,
            }
        );
    }

    #[test]
    fn usage_record_and_timeline_bucket_convert_to_dto() {
        let record = AppUsageRecord {
            exe_key: r"c:\apps\app.exe".to_string(),
            display_name: "app.exe".to_string(),
            exe_path: r"c:\apps\app.exe".to_string(),
            has_icon: true,
            internet_rx: 10,
            internet_tx: 20,
            local_rx: 30,
            local_tx: 40,
            vpn_rx: 50,
            vpn_tx: 60,
        };
        assert_eq!(
            AppUsageRecordDto::from(&record),
            AppUsageRecordDto {
                exe_key: r"c:\apps\app.exe".to_string(),
                display_name: "app.exe".to_string(),
                exe_path: r"c:\apps\app.exe".to_string(),
                has_icon: true,
                internet_rx: 10,
                internet_tx: 20,
                local_rx: 30,
                local_tx: 40,
                vpn_rx: 50,
                vpn_tx: 60,
            }
        );

        let bucket = TimelineBucket {
            bucket_ts: 1_700_000_000,
            internet_rx: 1,
            internet_tx: 2,
            local_rx: 3,
            local_tx: 4,
            vpn_rx: 5,
            vpn_tx: 6,
        };
        assert_eq!(
            TimelineBucketDto::from(&bucket),
            TimelineBucketDto {
                bucket_ts: 1_700_000_000,
                internet_rx: 1,
                internet_tx: 2,
                local_rx: 3,
                local_tx: 4,
                vpn_rx: 5,
                vpn_tx: 6,
            }
        );
    }

    #[test]
    fn speed_point_and_tick_payload_serialize_with_expected_json_keys() {
        let point = SpeedPoint {
            ts: 1_700_000_000,
            internet_rx_bps: 1_000.5,
            internet_tx_bps: 250.0,
            local_rx_bps: 50.0,
            local_tx_bps: 25.0,
        };
        let value = serde_json::to_value(point).expect("serialize speed point");
        assert_eq!(value["ts"], 1_700_000_000);
        assert_eq!(value["internet_rx_bps"], 1_000.5);
        assert_eq!(value["internet_tx_bps"], 250.0);
        assert_eq!(value["local_rx_bps"], 50.0);
        assert_eq!(value["local_tx_bps"], 25.0);

        let payload = TrafficTickPayload {
            apps: vec![AppTrafficSnapshotDto {
                app_name: "app.exe".to_string(),
                exe_path: r"c:\apps\app.exe".to_string(),
                internet_rx_bytes: 5,
                internet_tx_bytes: 4,
                local_rx_bytes: 3,
                local_tx_bytes: 2,
                vpn_rx_bytes: 50,
                vpn_tx_bytes: 40,
                rx_speed_bps: 1.0,
                tx_speed_bps: 0.5,
                vpn_rx_speed_bps: 2.0,
                vpn_tx_speed_bps: 1.5,
            }],
            point,
            vpn_active: true,
            vpn_adapters: vec!["WireGuard Tunnel".to_string()],
        };
        let payload = serde_json::to_value(&payload).expect("serialize tick payload");
        assert_eq!(payload["apps"][0]["app_name"], "app.exe");
        assert_eq!(payload["apps"][0]["exe_path"], r"c:\apps\app.exe");
        assert_eq!(payload["apps"][0]["rx_speed_bps"], 1.0);
        assert_eq!(payload["apps"][0]["vpn_rx_bytes"], 50);
        assert_eq!(payload["apps"][0]["vpn_tx_bytes"], 40);
        assert_eq!(payload["apps"][0]["vpn_rx_speed_bps"], 2.0);
        assert_eq!(payload["apps"][0]["vpn_tx_speed_bps"], 1.5);
        assert_eq!(payload["point"]["internet_rx_bps"], 1_000.5);
        assert_eq!(payload["vpn_active"], true);
        assert_eq!(payload["vpn_adapters"][0], "WireGuard Tunnel");
        // SpeedPoint stays direct-Internet-only (no VPN fields).
        let point_keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(point_keys.len(), 5);
    }

    #[test]
    fn app_status_dto_serializes_vpn_fields() {
        let dto = AppStatusDto {
            is_live: true,
            live_error: None,
            speed_history: Vec::new(),
            vpn_active: true,
            vpn_adapters: vec!["Tailscale".to_string(), "WireGuard".to_string()],
        };
        let value = serde_json::to_value(&dto).expect("serialize status");
        assert_eq!(value["is_live"], true);
        assert_eq!(value["vpn_active"], true);
        assert_eq!(value["vpn_adapters"][0], "Tailscale");
        assert_eq!(value["vpn_adapters"][1], "WireGuard");
    }

    #[test]
    fn settings_dto_serializes_expected_json_keys() {
        let dto = SettingsDto {
            autostart_enabled: true,
            is_admin: false,
            db_path: r"C:\Users\me\AppData\Local\NetWatch\usage.db".to_string(),
            db_size_bytes: 40_960,
        };
        let value = serde_json::to_value(&dto).expect("serialize settings");
        assert_eq!(value["autostart_enabled"], true);
        assert_eq!(value["is_admin"], false);
        assert_eq!(
            value["db_path"],
            r"C:\Users\me\AppData\Local\NetWatch\usage.db"
        );
        assert_eq!(value["db_size_bytes"], 40_960);
        assert_eq!(
            value.as_object().map(|object| object.len()),
            Some(4),
            "SettingsDto should expose exactly the four documented fields"
        );
    }

    #[test]
    fn friendly_live_error_explains_permission_failures_and_preserves_other_details() {
        let denied = "failed to start ETW network trace: ETW trace error: ETW I/O error: Access is denied. (os error 5)";
        let friendly = friendly_live_error_text(denied);
        assert!(friendly.contains("Administrator"), "got: {friendly}");
        assert!(friendly.contains("Historical usage"), "got: {friendly}");

        let other = "failed to start ETW network trace: provider not found";
        let friendly = friendly_live_error_text(other);
        assert!(
            friendly.contains("Live capture is unavailable"),
            "got: {friendly}"
        );
        assert!(friendly.contains("provider not found"), "got: {friendly}");
    }
}

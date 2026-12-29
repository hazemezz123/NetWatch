// Mirrors the JSON DTOs emitted by the Rust backend (`src-tauri/src/dto.rs`).

export interface SpeedPoint {
  ts: number;
  internet_rx_bps: number;
  internet_tx_bps: number;
  local_rx_bps: number;
  local_tx_bps: number;
}

export interface AppStatus {
  is_live: boolean;
  live_error: string | null;
  speed_history: SpeedPoint[];
  vpn_active: boolean;
  vpn_adapters: string[];
}

export interface Settings {
  autostart_enabled: boolean;
  is_admin: boolean;
  db_path: string;
  db_size_bytes: number;
}

export interface LiveAppSnapshot {
  app_name: string;
  exe_path: string;
  internet_rx_bytes: number;
  internet_tx_bytes: number;
  local_rx_bytes: number;
  local_tx_bytes: number;
  vpn_rx_bytes: number;
  vpn_tx_bytes: number;
  rx_speed_bps: number;
  tx_speed_bps: number;
  vpn_rx_speed_bps: number;
  vpn_tx_speed_bps: number;
}

export interface TrafficTickPayload {
  apps: LiveAppSnapshot[];
  point: SpeedPoint;
  vpn_active: boolean;
  vpn_adapters: string[];
}

export interface HistoryAppRecord {
  exe_key: string;
  display_name: string;
  exe_path: string;
  has_icon: boolean;
  internet_rx: number;
  internet_tx: number;
  local_rx: number;
  local_tx: number;
  vpn_rx: number;
  vpn_tx: number;
}

export interface TimelineBucket {
  bucket_ts: number;
  internet_rx: number;
  internet_tx: number;
  local_rx: number;
  local_tx: number;
  vpn_rx: number;
  vpn_tx: number;
}

export type HistoryRange = "today" | "7d" | "30d" | "all";

export type ViewTab = "live" | "history";

export type ViewMode = "live" | "history";

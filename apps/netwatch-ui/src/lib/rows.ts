import type { HistoryAppRecord, LiveAppSnapshot, ViewMode } from "../types";

/** Unified row shape for both live snapshots and history aggregates. */
export interface AppRow {
  /** `exe_path` for live rows, `exe_key` for history rows. Also the icon cache key. */
  key: string;
  name: string;
  exePath: string;
  /** Whether attempting to load a stored icon is worthwhile. */
  hasIcon: boolean;
  /** Direct (non-tunneled) Internet bytes. */
  internetRx: number;
  internetTx: number;
  localRx: number;
  localTx: number;
  /** VPN-tunneled Internet bytes, tracked separately to avoid double counting. */
  vpnRx: number;
  vpnTx: number;
  /** Current direct download speed in bytes/sec; always 0 for history rows. */
  rxSpeedBps: number;
  /** Current direct upload speed in bytes/sec; always 0 for history rows. */
  txSpeedBps: number;
  /** Current VPN-tunneled download speed in bytes/sec; always 0 for history rows. */
  vpnRxSpeedBps: number;
  /** Current VPN-tunneled upload speed in bytes/sec; always 0 for history rows. */
  vpnTxSpeedBps: number;
}

export type SortKey = "app" | "speed" | "down" | "up" | "totalInternet" | "local";
export type SortableColumn = Exclude<SortKey, "speed">;
export type SortDir = "asc" | "desc";

export interface SortState {
  key: SortKey;
  dir: SortDir;
}

export const DEFAULT_LIVE_SORT: SortState = { key: "speed", dir: "desc" };
export const DEFAULT_HISTORY_SORT: SortState = { key: "totalInternet", dir: "desc" };

export function rowsFromLive(apps: LiveAppSnapshot[]): AppRow[] {
  return apps.map((app) => ({
    key: app.exe_path,
    name: app.app_name,
    exePath: app.exe_path,
    hasIcon: true,
    internetRx: app.internet_rx_bytes,
    internetTx: app.internet_tx_bytes,
    localRx: app.local_rx_bytes,
    localTx: app.local_tx_bytes,
    vpnRx: app.vpn_rx_bytes,
    vpnTx: app.vpn_tx_bytes,
    rxSpeedBps: app.rx_speed_bps,
    txSpeedBps: app.tx_speed_bps,
    vpnRxSpeedBps: app.vpn_rx_speed_bps,
    vpnTxSpeedBps: app.vpn_tx_speed_bps,
  }));
}

export function rowsFromHistory(records: HistoryAppRecord[]): AppRow[] {
  return records.map((record) => ({
    key: record.exe_key,
    name: record.display_name,
    exePath: record.exe_path,
    hasIcon: record.has_icon,
    internetRx: record.internet_rx,
    internetTx: record.internet_tx,
    localRx: record.local_rx,
    localTx: record.local_tx,
    vpnRx: record.vpn_rx,
    vpnTx: record.vpn_tx,
    rxSpeedBps: 0,
    txSpeedBps: 0,
    vpnRxSpeedBps: 0,
    vpnTxSpeedBps: 0,
  }));
}

/** Direct Internet bytes only (used by KPIs, charts, and top-level totals). */
export function totalInternet(row: AppRow): number {
  return row.internetRx + row.internetTx;
}

/** VPN-tunneled Internet bytes only. */
export function totalVpn(row: AppRow): number {
  return row.vpnRx + row.vpnTx;
}

/** Visible external Internet bytes: direct Internet plus VPN-tunneled traffic. */
export function totalExternal(row: AppRow): number {
  return totalInternet(row) + totalVpn(row);
}

export function totalLocal(row: AppRow): number {
  return row.localRx + row.localTx;
}

/** Combined external active speed (direct + VPN, download + upload). */
export function activeSpeed(row: AppRow): number {
  return row.rxSpeedBps + row.txSpeedBps + row.vpnRxSpeedBps + row.vpnTxSpeedBps;
}

export function hasVpnTraffic(row: AppRow): boolean {
  return totalVpn(row) > 0;
}

export function defaultSortFor(mode: ViewMode): SortState {
  return mode === "live" ? { ...DEFAULT_LIVE_SORT } : { ...DEFAULT_HISTORY_SORT };
}

/** Next sort state when the user clicks a column header. */
export function nextSort(current: SortState, column: SortableColumn): SortState {
  if (current.key === column) {
    return { key: column, dir: current.dir === "desc" ? "asc" : "desc" };
  }
  return { key: column, dir: column === "app" ? "asc" : "desc" };
}

function primaryValue(row: AppRow, key: SortKey, mode: ViewMode): number | string {
  switch (key) {
    case "app":
      return row.name.toLowerCase();
    case "speed":
      return activeSpeed(row);
    case "down":
      return mode === "live"
        ? row.rxSpeedBps + row.vpnRxSpeedBps
        : row.internetRx + row.vpnRx;
    case "up":
      return mode === "live"
        ? row.txSpeedBps + row.vpnTxSpeedBps
        : row.internetTx + row.vpnTx;
    case "totalInternet":
      return totalExternal(row);
    case "local":
      return totalLocal(row);
  }
}

/** Return a new array sorted by `sort`, with deterministic name/key tie-breaks. */
export function sortRows(rows: AppRow[], sort: SortState, mode: ViewMode): AppRow[] {
  const factor = sort.dir === "asc" ? 1 : -1;
  return [...rows].sort((a, b) => {
    const aValue = primaryValue(a, sort.key, mode);
    const bValue = primaryValue(b, sort.key, mode);

    let cmp: number;
    if (typeof aValue === "string" && typeof bValue === "string") {
      cmp = aValue < bValue ? -1 : aValue > bValue ? 1 : 0;
    } else {
      cmp = (aValue as number) - (bValue as number);
    }
    if (cmp !== 0) return cmp * factor;

    const aName = a.name.toLowerCase();
    const bName = b.name.toLowerCase();
    if (aName !== bName) return aName < bName ? -1 : 1;
    return a.key < b.key ? -1 : a.key > b.key ? 1 : 0;
  });
}

/**
 * Filter by search text (name or executable path) and hide apps with no
 * external Internet bytes (direct or VPN) unless `showLocalOnly` is enabled.
 */
export function filterRows(rows: AppRow[], query: string, showLocalOnly: boolean): AppRow[] {
  const needle = query.trim().toLowerCase();
  return rows.filter((row) => {
    if (!showLocalOnly && totalExternal(row) <= 0) return false;
    if (needle === "") return true;
    return row.name.toLowerCase().includes(needle) || row.exePath.toLowerCase().includes(needle);
  });
}

export interface TopConsumer {
  key: string;
  name: string;
  total: number;
}

/** The app with the most direct Internet bytes, or null when nobody used the Internet. */
export function topConsumer(rows: AppRow[]): TopConsumer | null {
  let best: TopConsumer | null = null;
  for (const row of rows) {
    const total = totalInternet(row);
    if (total > 0 && (best === null || total > best.total)) {
      best = { key: row.key, name: row.name, total };
    }
  }
  return best;
}

/** Fraction (0..1) of total external (direct + VPN) bytes attributable to each row key. */
export function internetShares(rows: AppRow[]): Map<string, number> {
  let sum = 0;
  for (const row of rows) sum += totalExternal(row);
  const shares = new Map<string, number>();
  for (const row of rows) {
    shares.set(row.key, sum > 0 ? totalExternal(row) / sum : 0);
  }
  return shares;
}

/** Width percentage for the AppTable share bar, clamped to 0–100 with a 3% minimum. */
export function shareBarPercent(share: number): number {
  if (!Number.isFinite(share) || share <= 0) return 0;
  return Math.min(100, Math.max(share * 100, 3));
}

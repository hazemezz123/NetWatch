// Browser-only preview data. Used exclusively when the Tauri IPC bridge is
// absent (for example `bun run dev` opened in a normal browser). The desktop
// app always talks to the Rust backend in `src-tauri`.
//
// Append `?preview=history` to preview the History-only state,
// `?preview=vpn` to preview an active VPN adapter with tunneled traffic, or
// `?preview=update` to preview an available v1.2.0 in-app update.

import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import type {
  AppStatus,
  HistoryAppRecord,
  HistoryRange,
  LiveAppSnapshot,
  Settings,
  SpeedPoint,
  TimelineBucket,
  TrafficTickPayload,
} from "../types";
import type { UpdateHandle } from "./updater";

const previewParams =
  typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
const PREVIEW = previewParams?.get("preview");
const HISTORY_ONLY = PREVIEW === "history";
const VPN_PREVIEW = PREVIEW === "vpn";
const UPDATE_PREVIEW = PREVIEW === "update";
const MOCK_APP_VERSION = "1.1.0";

// In the VPN preview, split the mock external traffic into direct and
// tunneled portions. SpeedPoint (charts/KPIs/tray) carries direct only, while
// app rows show the combined direct + VPN total.
const VPN_SHARE = 0.45;
const MOCK_VPN_ADAPTERS = ["WireGuard Tunnel", "Tailscale"];

// Mutable state for the Settings modal preview. The non-elevated preview is
// never an administrator, which exercises the disabled startup toggle.
const MOCK_ADMIN = !HISTORY_ONLY;
const MOCK_DB_PATH = "C:\\Users\\hp\\AppData\\Local\\NetWatch\\usage.db";
let autostartEnabled = false;
let historyCleared = false;
let dbSizeBytes = 4_923_392;

function nowSec(): number {
  return Math.floor(Date.now() / 1000);
}

const PREVIEW_APPS = [
  {
    name: "chrome.exe",
    path: "c:\\program files\\google\\chrome\\application\\chrome.exe",
    rx: 1_050_000,
    tx: 92_000,
    vpnRx: 420_000,
    vpnTx: 40_000,
    local: false,
  },
  {
    name: "Code.exe",
    path: "c:\\users\\hp\\appdata\\local\\programs\\microsoft vs code\\code.exe",
    rx: 250_000,
    tx: 31_000,
    vpnRx: 0,
    vpnTx: 0,
    local: false,
  },
  {
    name: "Spotify.exe",
    path: "c:\\users\\hp\\appdata\\roaming\\spotify\\spotify.exe",
    rx: 180_000,
    tx: 6_000,
    vpnRx: 0,
    vpnTx: 0,
    local: false,
  },
  {
    name: "Discord.exe",
    path: "c:\\users\\hp\\appdata\\local\\discord\\app-1.0.9200\\discord.exe",
    rx: 84_000,
    tx: 21_000,
    vpnRx: 310_000,
    vpnTx: 78_000,
    local: false,
  },
  {
    name: "steam.exe",
    path: "c:\\program files (x86)\\steam\\steam.exe",
    rx: 28_000,
    tx: 1_400,
    vpnRx: 140_000,
    vpnTx: 6_000,
    local: false,
  },
  {
    // VPN-only app: no direct Internet bytes, zero local bytes. In the VPN
    // preview it must stay visible even with "Show local-only apps" off.
    name: "telegram.exe",
    path: "c:\\users\\hp\\appdata\\roaming\\telegram desktop\\telegram.exe",
    rx: 0,
    tx: 0,
    vpnRx: 62_000,
    vpnTx: 9_000,
    local: false,
  },
  {
    name: "explorer.exe",
    path: "c:\\windows\\explorer.exe",
    rx: 0,
    tx: 0,
    vpnRx: 0,
    vpnTx: 0,
    local: true,
  },
] as const;

function waveform(t: number): { rx: number; tx: number } {
  const swell = Math.max(0, Math.sin(t / 7.4 + 0.4)) ** 7;
  const rx = Math.max(
    0,
    2_050_000 +
      1_050_000 * Math.sin(t / 5.4) +
      620_000 * Math.sin(t / 2.15 + 1.3) +
      1_900_000 * swell,
  );
  const tx = Math.max(0, 96_000 + 58_000 * Math.sin(t / 3.8 + 0.8) + 22_000 * Math.sin(t / 1.9));
  return { rx, tx };
}

function directShare(t: number): { rx: number; tx: number; vpnRatio: number } {
  const { rx, tx } = waveform(t);
  if (!VPN_PREVIEW) return { rx, tx, vpnRatio: 0 };
  const direct = 1 - VPN_SHARE;
  return {
    rx: rx * direct,
    tx: tx * direct,
    vpnRatio: VPN_SHARE / direct,
  };
}

const bootTs = nowSec();
const livePoints: SpeedPoint[] = [];
for (let i = 0; i < 60; i += 1) {
  const t = bootTs - 59 + i;
  const { rx, tx } = directShare(t);
  livePoints.push({
    ts: t,
    internet_rx_bps: rx,
    internet_tx_bps: tx,
    local_rx_bps: 0,
    local_tx_bps: 0,
  });
}

function liveSnapshot(): LiveAppSnapshot[] {
  const totalRx = livePoints.reduce((sum, point) => sum + point.internet_rx_bps, 0);
  const totalTx = livePoints.reduce((sum, point) => sum + point.internet_tx_bps, 0);
  const last = livePoints[livePoints.length - 1]!;
  const { vpnRatio } = directShare(last.ts);
  const totalVpnRx = totalRx * vpnRatio;
  const totalVpnTx = totalTx * vpnRatio;

  const rxWeight = PREVIEW_APPS.reduce((sum, app) => sum + app.rx, 0);
  const txWeight = PREVIEW_APPS.reduce((sum, app) => sum + app.tx, 0);
  const vpnRxWeight = PREVIEW_APPS.reduce((sum, app) => sum + app.vpnRx, 0);
  const vpnTxWeight = PREVIEW_APPS.reduce((sum, app) => sum + app.vpnTx, 0);

  return PREVIEW_APPS.map((app) => {
    const rxRatio = rxWeight > 0 ? app.rx / rxWeight : 0;
    const txRatio = txWeight > 0 ? app.tx / txWeight : 0;
    const vpnRxRatio = vpnRxWeight > 0 ? app.vpnRx / vpnRxWeight : 0;
    const vpnTxRatio = vpnTxWeight > 0 ? app.vpnTx / vpnTxWeight : 0;
    return {
      app_name: app.name,
      exe_path: app.path,
      internet_rx_bytes: Math.round(totalRx * rxRatio),
      internet_tx_bytes: Math.round(totalTx * txRatio),
      local_rx_bytes: app.local ? 3_412_000 : 8_400,
      local_tx_bytes: app.local ? 96_000 : 1_200,
      vpn_rx_bytes: Math.round(totalVpnRx * vpnRxRatio),
      vpn_tx_bytes: Math.round(totalVpnTx * vpnTxRatio),
      rx_speed_bps: last.internet_rx_bps * rxRatio,
      tx_speed_bps: last.internet_tx_bps * txRatio,
      vpn_rx_speed_bps: last.internet_rx_bps * vpnRatio * vpnRxRatio,
      vpn_tx_speed_bps: last.internet_tx_bps * vpnRatio * vpnTxRatio,
    };
  });
}

export async function mockGetStatus(): Promise<AppStatus> {
  return {
    is_live: !HISTORY_ONLY,
    live_error: HISTORY_ONLY
      ? "Live capture requires running NetWatch as Administrator. Historical usage remains available."
      : null,
    speed_history: HISTORY_ONLY ? [] : livePoints.map((point) => ({ ...point })),
    vpn_active: VPN_PREVIEW,
    vpn_adapters: VPN_PREVIEW ? [...MOCK_VPN_ADAPTERS] : [],
  };
}

export async function mockGetLiveSnapshot(): Promise<LiveAppSnapshot[]> {
  return HISTORY_ONLY ? [] : liveSnapshot();
}

export function mockSubscribeTicks(handler: (payload: TrafficTickPayload) => void): () => void {
  if (HISTORY_ONLY) return () => {};
  const timer = setInterval(() => {
    const ts = nowSec();
    const { rx, tx } = directShare(ts);
    const point: SpeedPoint = {
      ts,
      internet_rx_bps: rx,
      internet_tx_bps: tx,
      local_rx_bps: 0,
      local_tx_bps: 0,
    };
    livePoints.push(point);
    if (livePoints.length > 60) livePoints.shift();
    handler({
      apps: liveSnapshot(),
      point,
      vpn_active: VPN_PREVIEW,
      vpn_adapters: VPN_PREVIEW ? [...MOCK_VPN_ADAPTERS] : [],
    });
  }, 1000);
  return () => clearInterval(timer);
}

const HISTORY_APPS = [
  {
    name: "chrome.exe",
    key: "c:\\program files\\google\\chrome\\application\\chrome.exe",
    baseRx: 5_820_000_000,
    baseTx: 214_000_000,
    baseLocalRx: 12_000_000,
    baseLocalTx: 1_200_000,
    baseVpnRx: 2_100_000_000,
    baseVpnTx: 120_000_000,
  },
  {
    name: "Code.exe",
    key: "c:\\users\\hp\\appdata\\local\\programs\\microsoft vs code\\code.exe",
    baseRx: 1_380_000_000,
    baseTx: 96_000_000,
    baseLocalRx: 9_400_000,
    baseLocalTx: 860_000,
    baseVpnRx: 0,
    baseVpnTx: 0,
  },
  {
    name: "Spotify.exe",
    key: "c:\\users\\hp\\appdata\\roaming\\spotify\\spotify.exe",
    baseRx: 420_000_000,
    baseTx: 30_000_000,
    baseLocalRx: 1_100_000,
    baseLocalTx: 140_000,
    baseVpnRx: 0,
    baseVpnTx: 0,
  },
  {
    name: "Discord.exe",
    key: "c:\\users\\hp\\appdata\\local\\discord\\app-1.0.9200\\discord.exe",
    baseRx: 210_000_000,
    baseTx: 44_000_000,
    baseLocalRx: 2_600_000,
    baseLocalTx: 220_000,
    baseVpnRx: 520_000_000,
    baseVpnTx: 88_000_000,
  },
  {
    name: "steam.exe",
    key: "c:\\program files (x86)\\steam\\steam.exe",
    baseRx: 940_000_000,
    baseTx: 41_000_000,
    baseLocalRx: 5_200_000,
    baseLocalTx: 310_000,
    baseVpnRx: 260_000_000,
    baseVpnTx: 14_000_000,
  },
  {
    name: "telegram.exe",
    key: "c:\\users\\hp\\appdata\\roaming\\telegram desktop\\telegram.exe",
    baseRx: 0,
    baseTx: 0,
    baseLocalRx: 0,
    baseLocalTx: 0,
    baseVpnRx: 160_000_000,
    baseVpnTx: 22_000_000,
  },
  {
    name: "explorer.exe",
    key: "c:\\windows\\explorer.exe",
    baseRx: 0,
    baseTx: 0,
    baseLocalRx: 148_000_000,
    baseLocalTx: 9_400_000,
    baseVpnRx: 0,
    baseVpnTx: 0,
  },
] as const;

const RANGE_FACTOR: Record<HistoryRange, number> = {
  today: 0.055,
  "7d": 0.29,
  "30d": 0.9,
  all: 1,
};

const RANGE_DAYS: Record<HistoryRange, number> = {
  today: 1,
  "7d": 7,
  "30d": 30,
  all: 75,
};

export async function mockGetHistoryApps(range: HistoryRange): Promise<HistoryAppRecord[]> {
  if (historyCleared) return [];
  const factor = RANGE_FACTOR[range];
  const directScale = VPN_PREVIEW ? 1 - VPN_SHARE : 1;
  return HISTORY_APPS.map((app, index) => {
    const wobble = 0.82 + 0.18 * Math.sin(index * 1.9 + factor * 3);
    const scale = factor * wobble;
    const localScale = Math.min(1, factor * 1.4);
    return {
      exe_key: app.key,
      display_name: app.name,
      exe_path: app.key,
      has_icon: false,
      internet_rx: Math.round(app.baseRx * scale * directScale),
      internet_tx: Math.round(app.baseTx * scale * directScale),
      local_rx: Math.round(app.baseLocalRx * localScale),
      local_tx: Math.round(app.baseLocalTx * localScale),
      vpn_rx: VPN_PREVIEW ? Math.round(app.baseVpnRx * scale) : 0,
      vpn_tx: VPN_PREVIEW ? Math.round(app.baseVpnTx * scale) : 0,
    };
  }).sort(
    (a, b) =>
      b.internet_rx + b.internet_tx + b.vpn_rx + b.vpn_tx -
        (a.internet_rx + a.internet_tx + a.vpn_rx + a.vpn_tx) ||
      b.local_rx + b.local_tx - (a.local_rx + a.local_tx),
  );
}

export async function mockGetHistoryTimeline(range: HistoryRange): Promise<TimelineBucket[]> {
  if (historyCleared) return [];
  const now = nowSec();
  const currentHour = now - (now % 3600);
  const days = RANGE_DAYS[range];
  const firstHour = currentHour - (days * 24 - 1) * 3600;
  const buckets: TimelineBucket[] = [];
  const directScale = VPN_PREVIEW ? 1 - VPN_SHARE : 1;

  for (let ts = firstHour; ts <= currentHour; ts += 3600) {
    const hour = new Date(ts * 1000).getHours();
    const daytime = hour >= 7 && hour <= 23 ? Math.sin(((hour - 7) / 17) * Math.PI) : 0;
    const base = 0.16 + 0.84 * daytime;
    const dayIndex = Math.floor(ts / 86_400);
    const dayWobble = 0.72 + 0.28 * Math.sin(dayIndex * 1.7 + 0.6);
    const jitter = 0.85 + 0.15 * Math.sin((ts / 3600) * 2.3);
    const traffic = 26_000_000 * base * dayWobble * jitter;
    const rx = Math.round(traffic * 0.86 * directScale);
    const tx = Math.round(traffic * 0.14 * directScale);
    const local = Math.round(traffic * 0.045);
    buckets.push({
      bucket_ts: ts,
      internet_rx: rx,
      internet_tx: tx,
      local_rx: local,
      local_tx: Math.round(local * 0.18),
      vpn_rx: VPN_PREVIEW ? Math.round(traffic * 0.86 * VPN_SHARE) : 0,
      vpn_tx: VPN_PREVIEW ? Math.round(traffic * 0.14 * VPN_SHARE) : 0,
    });
  }
  return buckets;
}

export async function mockGetAppIcon(_exeKey: string): Promise<string | null> {
  return null;
}

export async function mockRestartAsAdmin(): Promise<boolean> {
  // Simulate the user dismissing the UAC prompt so the cancel path is easy to
  // preview in a browser without a real elevation handoff.
  return false;
}

export async function mockGetSettings(): Promise<Settings> {
  return {
    autostart_enabled: autostartEnabled,
    is_admin: MOCK_ADMIN,
    db_path: MOCK_DB_PATH,
    db_size_bytes: dbSizeBytes,
  };
}

export async function mockSetAutostart(enabled: boolean): Promise<boolean> {
  if (!MOCK_ADMIN) {
    throw new Error("Administrator privileges are required to change launch at startup.");
  }
  autostartEnabled = enabled;
  return autostartEnabled;
}

export async function mockOpenDataFolder(): Promise<void> {
  // Browser preview has no Explorer handoff to trigger.
}

export async function mockClearHistory(): Promise<void> {
  historyCleared = true;
  // Mirrors the real VACUUM: only the empty schema pages remain.
  dbSizeBytes = 4_096;
}

export async function mockGetAppVersion(): Promise<string> {
  return MOCK_APP_VERSION;
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function simulateMockDownload(onEvent?: (event: DownloadEvent) => void): Promise<void> {
  const totalBytes = 3_100_126;
  onEvent?.({ event: "Started", data: { contentLength: totalBytes } });
  return new Promise((resolve) => {
    const durationMs = 2_800;
    const startedAt = Date.now();
    let sentBytes = 0;

    const step = () => {
      const elapsed = Date.now() - startedAt;
      const t = Math.min(1, elapsed / durationMs);
      const eased = t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2;
      const target = Math.round(totalBytes * eased);
      if (target > sentBytes) {
        onEvent?.({ event: "Progress", data: { chunkLength: target - sentBytes } });
        sentBytes = target;
      }
      if (t >= 1) {
        if (sentBytes < totalBytes) {
          onEvent?.({ event: "Progress", data: { chunkLength: totalBytes - sentBytes } });
        }
        onEvent?.({ event: "Finished" });
        resolve();
        return;
      }
      setTimeout(step, 32);
    };
    step();
  });
}

function createMockUpdate(): UpdateHandle {
  return {
    version: "1.2.0",
    date: "2026-12-29T12:00:00Z",
    body: [
      "What's new in NetWatch v1.2.0",
      "",
      "- Faster live capture startup and lower memory use",
      "- Per-app update progress and a calmer Settings layout",
      "- Reliability fixes for installer handoff on Windows",
    ].join("\n"),
    async download(onEvent) {
      await simulateMockDownload(onEvent);
    },
    async install() {
      // The real Windows install closes the app. Keep the preview on the
      // installing state briefly so the handoff text is visible.
      await delay(1_400);
    },
    async close() {},
  };
}

export async function mockCheckForUpdate(): Promise<UpdateHandle | null> {
  if (!UPDATE_PREVIEW) {
    await delay(300);
    return null;
  }
  await delay(500);
  return createMockUpdate();
}

export async function mockPrepareForUpdate(): Promise<void> {
  // Browser preview has no background capture or Windows installer to stop.
}

export async function mockAbortUpdateExit(): Promise<void> {
  // Browser preview has no background capture to restart.
}

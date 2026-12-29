// Pure updater state/progress helpers shared by the hook, UI, and tests.

import type { DownloadEvent } from "@tauri-apps/plugin-updater";

export type UpdaterPhase =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "downloading"
  | "installing"
  | "error";

export interface AvailableUpdateInfo {
  version: string;
  notes: string | null;
  date: string | null;
}

export interface DownloadProgress {
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
}

export type UpdaterState =
  | { phase: "idle" }
  | { phase: "checking" }
  | { phase: "up-to-date" }
  | ({ phase: "available" } & AvailableUpdateInfo)
  | ({ phase: "downloading"; version: string } & DownloadProgress)
  | { phase: "installing"; version: string }
  | { phase: "error"; message: string };

/**
 * Structural subset of the plugin's `Update` handle used by the hook. Keeping
 * it narrow lets the browser preview supply a mock implementation.
 */
export interface UpdateHandle {
  version: string;
  body?: string | null;
  date?: string | null;
  download(onEvent?: (event: DownloadEvent) => void): Promise<void>;
  install(): Promise<void>;
  close(): Promise<void>;
}

export function idleState(): UpdaterState {
  return { phase: "idle" };
}

export function checkingState(): UpdaterState {
  return { phase: "checking" };
}

export function upToDateState(): UpdaterState {
  return { phase: "up-to-date" };
}

export function availableState(update: {
  version: string;
  body?: string | null;
  date?: string | null;
}): UpdaterState {
  const notes = update.body?.trim();
  const date = update.date?.trim();
  return {
    phase: "available",
    version: update.version.trim(),
    notes: notes ? notes : null,
    date: date ? date : null,
  };
}

export function initialDownloadProgress(totalBytes = 0): DownloadProgress {
  return {
    downloadedBytes: 0,
    totalBytes: normalizeByteCount(totalBytes),
    percent: 0,
  };
}

export function downloadPercent(downloadedBytes: number, totalBytes: number): number {
  const downloaded = normalizeByteCount(downloadedBytes);
  const total = normalizeByteCount(totalBytes);
  if (downloaded === 0 || total === 0) return 0;
  return Math.min(100, Math.floor((downloaded / total) * 100));
}

export function reduceDownloadProgress(
  progress: DownloadProgress,
  event: DownloadEvent,
): DownloadProgress {
  const base: DownloadProgress = {
    downloadedBytes: normalizeByteCount(progress.downloadedBytes),
    totalBytes: normalizeByteCount(progress.totalBytes),
    percent: clampPercent(progress.percent),
  };

  if (event.event === "Started") {
    const contentLength = normalizeByteCount(event.data.contentLength ?? 0);
    const totalBytes = contentLength > 0 ? contentLength : base.totalBytes;
    return { downloadedBytes: 0, totalBytes, percent: 0 };
  }

  if (event.event === "Progress") {
    const downloadedBytes = base.downloadedBytes + normalizeByteCount(event.data.chunkLength);
    return {
      downloadedBytes,
      totalBytes: base.totalBytes,
      percent: downloadPercent(downloadedBytes, base.totalBytes),
    };
  }

  // Finished: normalize to the full size so the bar lands exactly on 100%.
  const totalBytes = base.totalBytes > 0 ? base.totalBytes : base.downloadedBytes;
  return { downloadedBytes: totalBytes, totalBytes, percent: 100 };
}

export function downloadingState(version: string, progress: DownloadProgress): UpdaterState {
  return {
    phase: "downloading",
    version,
    downloadedBytes: normalizeByteCount(progress.downloadedBytes),
    totalBytes: normalizeByteCount(progress.totalBytes),
    percent: clampPercent(progress.percent),
  };
}

export function installingState(version: string): UpdaterState {
  return { phase: "installing", version };
}

export function errorState(message: string): UpdaterState {
  const trimmed = message.trim();
  return {
    phase: "error",
    message: trimmed || "Update failed. Please try again.",
  };
}

/** Format an RFC 3339 release date as a short UTC date label. */
export function formatUpdateDate(date: string | null | undefined): string | null {
  if (!date) return null;
  const parsed = new Date(date);
  if (Number.isNaN(parsed.getTime())) return null;
  return new Intl.DateTimeFormat("en-US", {
    year: "numeric",
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  }).format(parsed);
}

function normalizeByteCount(value: number): number {
  return Number.isFinite(value) && value > 0 ? value : 0;
}

function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, value));
}

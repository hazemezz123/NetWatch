// Thin bridge to the Rust commands and events. Falls back to deterministic
// preview data when running outside the Tauri runtime (plain browser dev).

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { check } from "@tauri-apps/plugin-updater";
import type { UpdateHandle } from "./updater";
import type {
  AppStatus,
  HistoryAppRecord,
  HistoryRange,
  LiveAppSnapshot,
  Settings,
  TimelineBucket,
  TrafficTickPayload,
} from "../types";
import * as mock from "./mockBackend";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function getStatus(): Promise<AppStatus> {
  if (!isTauriRuntime()) return mock.mockGetStatus();
  return invoke<AppStatus>("get_app_status");
}

export async function getLiveSnapshot(): Promise<LiveAppSnapshot[]> {
  if (!isTauriRuntime()) return mock.mockGetLiveSnapshot();
  return invoke<LiveAppSnapshot[]>("get_live_snapshot");
}

export async function getHistoryApps(range: HistoryRange): Promise<HistoryAppRecord[]> {
  if (!isTauriRuntime()) return mock.mockGetHistoryApps(range);
  return invoke<HistoryAppRecord[]>("get_history_apps", { range });
}

export async function getHistoryTimeline(range: HistoryRange): Promise<TimelineBucket[]> {
  if (!isTauriRuntime()) return mock.mockGetHistoryTimeline(range);
  return invoke<TimelineBucket[]>("get_history_timeline", { range });
}

export async function getAppIcon(exeKey: string): Promise<string | null> {
  if (!isTauriRuntime()) return mock.mockGetAppIcon(exeKey);
  return invoke<string | null>("get_app_icon", { exeKey });
}

export async function onTrafficTick(
  handler: (payload: TrafficTickPayload) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    const unlisten = mock.mockSubscribeTicks(handler);
    return () => unlisten();
  }
  return listen<TrafficTickPayload>("traffic-tick", (event) => handler(event.payload));
}

/**
 * Relaunch elevated. Resolves `true` once the elevated copy was launched (this
 * process is already exiting), `false` if the UAC prompt was cancelled, and
 * rejects for unexpected launch failures. The current app keeps running on
 * both `false` and rejection.
 */
export async function restartAsAdmin(): Promise<boolean> {
  if (!isTauriRuntime()) return mock.mockRestartAsAdmin();
  return invoke<boolean>("restart_as_admin");
}

export async function getSettings(): Promise<Settings> {
  if (!isTauriRuntime()) return mock.mockGetSettings();
  return invoke<Settings>("get_settings");
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return mock.mockSetAutostart(enabled);
  return invoke<boolean>("set_autostart", { enabled });
}

export async function openDataFolder(): Promise<void> {
  if (!isTauriRuntime()) return mock.mockOpenDataFolder();
  return invoke<void>("open_data_folder");
}

export async function clearHistory(): Promise<void> {
  if (!isTauriRuntime()) return mock.mockClearHistory();
  return invoke<void>("clear_history");
}

export async function getAppVersion(): Promise<string> {
  if (!isTauriRuntime()) return mock.mockGetAppVersion();
  return invoke<string>("get_app_version");
}

export async function checkForAppUpdate(): Promise<UpdateHandle | null> {
  if (!isTauriRuntime()) return mock.mockCheckForUpdate();
  const update = await check();
  return update;
}

/** Allow the app to close and flush background capture before installation. */
export async function prepareForUpdate(): Promise<void> {
  if (!isTauriRuntime()) return mock.mockPrepareForUpdate();
  return invoke<void>("prepare_for_update");
}

/** Roll back the update handoff if installation fails before closing. */
export async function abortUpdateExit(): Promise<void> {
  if (!isTauriRuntime()) return mock.mockAbortUpdateExit();
  return invoke<void>("abort_update_exit");
}

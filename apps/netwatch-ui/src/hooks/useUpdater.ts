import { useCallback, useEffect, useRef, useState } from "react";
import {
  abortUpdateExit,
  checkForAppUpdate,
  getAppVersion,
  prepareForUpdate,
} from "../lib/backend";
import { errorMessage } from "../lib/errors";
import {
  availableState,
  checkingState,
  downloadingState,
  errorState,
  idleState,
  initialDownloadProgress,
  installingState,
  reduceDownloadProgress,
  upToDateState,
  type UpdateHandle,
  type UpdaterState,
} from "../lib/updater";

/** Quiet startup check runs once, a few seconds after the window settles. */
export const SILENT_UPDATE_CHECK_DELAY_MS = 5_000;

export interface UpdaterController {
  state: UpdaterState;
  currentVersion: string | null;
  checkForUpdates: () => Promise<void>;
  downloadAndInstall: () => Promise<void>;
}

export function useUpdater(): UpdaterController {
  const [state, setState] = useState<UpdaterState>(() => idleState());
  const [currentVersion, setCurrentVersion] = useState<string | null>(null);
  const updateRef = useRef<UpdateHandle | null>(null);
  const operationRef = useRef(0);
  const stateRef = useRef<UpdaterState>(state);
  const mountedRef = useRef(true);

  const publishState = useCallback((next: UpdaterState) => {
    stateRef.current = next;
    setState(next);
  }, []);

  const releaseUpdateHandle = useCallback(() => {
    const handle = updateRef.current;
    updateRef.current = null;
    if (handle) {
      void handle.close().catch(() => {});
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      const handle = updateRef.current;
      updateRef.current = null;
      if (handle) void handle.close().catch(() => {});
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    void getAppVersion()
      .then((version) => {
        if (!cancelled) setCurrentVersion(version);
      })
      .catch(() => {
        // Keep the version unknown rather than failing the Settings dialog.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // One silent startup check. Failures (offline, missing latest.json yet, rate
  // limits) are ignored without surfacing an error banner.
  useEffect(() => {
    let cancelled = false;
    const timer = window.setTimeout(() => {
      if (cancelled || operationRef.current !== 0 || stateRef.current.phase !== "idle") {
        return;
      }
      const operation = ++operationRef.current;
      void checkForAppUpdate()
        .then((update) => {
          if (cancelled || operation !== operationRef.current || !mountedRef.current) {
            if (update) void update.close().catch(() => {});
            return;
          }
          if (update) {
            updateRef.current = update;
            publishState(availableState(update));
          } else {
            publishState(upToDateState());
          }
        })
        .catch(() => {
          // Intentionally silent: the user can still check manually in Settings.
        });
    }, SILENT_UPDATE_CHECK_DELAY_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [publishState]);

  const checkForUpdates = useCallback(async () => {
    const phase = stateRef.current.phase;
    if (phase === "checking" || phase === "downloading" || phase === "installing") return;

    const operation = ++operationRef.current;
    releaseUpdateHandle();
    publishState(checkingState());
    try {
      const update = await checkForAppUpdate();
      if (operation !== operationRef.current || !mountedRef.current) {
        if (update) void update.close().catch(() => {});
        return;
      }
      if (update) {
        updateRef.current = update;
        publishState(availableState(update));
      } else {
        publishState(upToDateState());
      }
    } catch (error) {
      if (operation !== operationRef.current || !mountedRef.current) return;
      publishState(errorState(errorMessage(error)));
    }
  }, [publishState, releaseUpdateHandle]);

  const downloadAndInstall = useCallback(async () => {
    const update = updateRef.current;
    if (!update || stateRef.current.phase !== "available") return;

    const version = update.version;
    const operation = ++operationRef.current;
    let progress = initialDownloadProgress();
    publishState(downloadingState(version, progress));

    try {
      // Download while monitoring stays active; only hand off once complete.
      await update.download((event) => {
        progress = reduceDownloadProgress(progress, event);
        if (operation !== operationRef.current || !mountedRef.current) return;
        publishState(downloadingState(version, progress));
      });
    } catch (error) {
      if (operation !== operationRef.current || !mountedRef.current) return;
      publishState(errorState(errorMessage(error)));
      return;
    }

    if (operation !== operationRef.current || !mountedRef.current) return;

    publishState(installingState(version));
    try {
      await prepareForUpdate();
      await update.install();
    } catch (error) {
      try {
        await abortUpdateExit();
      } catch (abortError) {
        console.error("NetWatch: failed to roll back update exit", abortError);
      }
      if (operation === operationRef.current && mountedRef.current) {
        publishState(errorState(errorMessage(error)));
      }
    }
  }, [publishState]);

  return {
    state,
    currentVersion,
    checkForUpdates,
    downloadAndInstall,
  };
}

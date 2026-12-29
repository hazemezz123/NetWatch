import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
} from "react";
import type { UpdaterController } from "../hooks/useUpdater";
import { clearHistory, getSettings, openDataFolder, setAutostart } from "../lib/backend";
import { errorMessage } from "../lib/errors";
import { formatBytes } from "../lib/format";
import { formatUpdateDate } from "../lib/updater";
import type { Settings } from "../types";
import { CloseIcon, FolderIcon, ShieldIcon, SpinnerIcon } from "./icons";

function autostartHelperText(isAdmin: boolean): string {
  return isAdmin
    ? "Launches minimized to the tray at sign-in, with no UAC prompt."
    : "Requires Administrator privileges to modify";
}

export function SettingsModal({
  onClose,
  onHistoryCleared,
  updater,
  focusUpdates = false,
}: {
  onClose: () => void;
  onHistoryCleared: () => void;
  updater: UpdaterController;
  focusUpdates?: boolean;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [togglingAutostart, setTogglingAutostart] = useState(false);
  const [startupError, setStartupError] = useState<string | null>(null);

  const [openingFolder, setOpeningFolder] = useState(false);
  const [folderError, setFolderError] = useState<string | null>(null);

  const [confirmingClear, setConfirmingClear] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [clearError, setClearError] = useState<string | null>(null);
  const [historyCleared, setHistoryCleared] = useState(false);

  const updateState = updater.state;
  const updateChecking = updateState.phase === "checking";
  const updateBusy = updateState.phase === "downloading" || updateState.phase === "installing";
  const busy = togglingAutostart || clearing || updateBusy;
  const panelRef = useRef<HTMLDivElement | null>(null);
  const updatesSectionRef = useRef<HTMLElement | null>(null);
  const updatesHeadingRef = useRef<HTMLHeadingElement | null>(null);
  const releaseDate =
    updateState.phase === "available" ? formatUpdateDate(updateState.date) : null;

  const loadSettings = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      setSettings(await getSettings());
    } catch (error) {
      setLoadError(errorMessage(error));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSettings();
  }, [loadSettings]);

  // Move focus into the dialog on open and restore it to the gear button on close.
  useEffect(() => {
    const previous =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    panelRef.current?.focus();
    return () => previous?.focus();
  }, []);

  // The header update pill opens Settings straight at the Updates section.
  useEffect(() => {
    if (!focusUpdates || !settings) return;
    updatesSectionRef.current?.scrollIntoView({ block: "nearest" });
    updatesHeadingRef.current?.focus({ preventScroll: true });
  }, [focusUpdates, settings]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || busy) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [busy, onClose]);

  const handleBackdropMouseDown = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.target === event.currentTarget && !busy) onClose();
  };

  const handleToggleAutostart = async () => {
    if (!settings || !settings.is_admin || togglingAutostart) return;
    const next = !settings.autostart_enabled;
    setTogglingAutostart(true);
    setStartupError(null);
    try {
      const actual = await setAutostart(next);
      setSettings((current) => (current ? { ...current, autostart_enabled: actual } : current));
    } catch (error) {
      setStartupError(errorMessage(error));
    } finally {
      setTogglingAutostart(false);
    }
  };

  const handleOpenFolder = async () => {
    if (openingFolder) return;
    setOpeningFolder(true);
    setFolderError(null);
    try {
      await openDataFolder();
    } catch (error) {
      setFolderError(errorMessage(error));
    } finally {
      setOpeningFolder(false);
    }
  };

  const handleConfirmClear = async () => {
    if (clearing) return;
    setClearing(true);
    setClearError(null);
    setHistoryCleared(false);
    try {
      await clearHistory();
      setConfirmingClear(false);
      setHistoryCleared(true);
      onHistoryCleared();
      // Re-read the size after VACUUM; clearing itself already succeeded.
      try {
        setSettings(await getSettings());
      } catch {
        // Keeping the previous size readout is harmless here.
      }
    } catch (error) {
      setClearError(errorMessage(error));
    } finally {
      setClearing(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-black/60 p-4 backdrop-blur-[2px] sm:p-6"
      onMouseDown={handleBackdropMouseDown}
    >
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        tabIndex={-1}
        className="relative my-auto flex max-h-[calc(100vh-2rem)] w-full max-w-[520px] flex-col overflow-hidden rounded-2xl border border-white/10 bg-[#101319] shadow-[0_24px_80px_-20px_rgba(0,0,0,0.85)] outline-none sm:max-h-[calc(100vh-3rem)]"
      >
        <div className="flex shrink-0 items-start justify-between gap-4 border-b border-hairline px-5 py-4">
          <div>
            <h2
              id="settings-title"
              className="text-[15px] font-semibold tracking-[-0.01em] text-ink"
            >
              Settings
            </h2>
            <p className="mt-0.5 text-xs text-muted">Startup, storage, and app updates.</p>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={busy}
            aria-label="Close settings"
            className="-mr-1.5 -mt-1 inline-flex size-7 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-white/[0.06] hover:text-slate-200 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:opacity-50"
          >
            <CloseIcon className="size-3.5" />
          </button>
        </div>

        {loading && !settings ? (
          <div className="flex items-center justify-center gap-2 px-5 py-16 text-[13px] text-muted">
            <SpinnerIcon className="size-4 animate-spin" />
            Loading settings…
          </div>
        ) : loadError && !settings ? (
          <div className="flex flex-col items-center gap-3 px-5 py-14 text-center">
            <p className="text-[13px] leading-6 text-rose-300/90">
              Couldn’t load settings: {loadError}
            </p>
            <button
              type="button"
              onClick={() => void loadSettings()}
              className="inline-flex h-8 items-center rounded-lg border border-hairline bg-white/[0.04] px-3 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
            >
              Try again
            </button>
          </div>
        ) : settings ? (
          <>
            <div className="min-h-0 flex-1 space-y-6 overflow-y-auto px-5 py-5">
              <section aria-labelledby="settings-startup-heading">
                <h3
                  id="settings-startup-heading"
                  className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted"
                >
                  Startup
                </h3>
                <div className="mt-2.5 flex items-start justify-between gap-4 rounded-xl border border-hairline bg-white/[0.02] px-4 py-3.5">
                  <div className="min-w-0">
                    <p id="autostart-label" className="text-[13px] font-medium text-ink">
                      Start with Windows
                    </p>
                    <p
                      id="autostart-help"
                      className={`mt-0.5 text-xs leading-5 ${
                        settings.is_admin ? "text-muted" : "text-amber-200/70"
                      }`}
                    >
                      {autostartHelperText(settings.is_admin)}
                    </p>
                    {startupError ? (
                      <p role="alert" className="mt-1.5 text-xs leading-5 text-rose-300/90">
                        {startupError}
                      </p>
                    ) : null}
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={settings.autostart_enabled}
                    aria-label="Start with Windows (minimized, no UAC)"
                    aria-describedby="autostart-help"
                    disabled={!settings.is_admin || togglingAutostart}
                    onClick={() => void handleToggleAutostart()}
                    className={`relative mt-0.5 inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:cursor-not-allowed disabled:opacity-45 ${
                      settings.autostart_enabled
                        ? "border-sky-400/50 bg-sky-400/25"
                        : "border-hairline bg-white/[0.06]"
                    }`}
                  >
                    <span
                      aria-hidden="true"
                      className={`block size-3.5 rounded-full transition-transform duration-150 ${
                        settings.autostart_enabled
                          ? "translate-x-[18px] bg-sky-300"
                          : "translate-x-[2px] bg-slate-400"
                      } ${togglingAutostart ? "animate-pulse-soft" : ""}`}
                    />
                  </button>
                </div>
              </section>

              <section aria-labelledby="settings-storage-heading">
                <h3
                  id="settings-storage-heading"
                  className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted"
                >
                  Storage
                </h3>
                <div className="mt-2.5 overflow-hidden rounded-xl border border-hairline bg-white/[0.02]">
                  <div className="px-4 py-3.5">
                    <div className="flex items-baseline justify-between gap-3">
                      <span className="text-[13px] font-medium text-ink">History database</span>
                      <span
                        title={`${settings.db_size_bytes.toLocaleString("en-US")} bytes`}
                        className="text-xs font-medium text-slate-200 tabular-nums"
                      >
                        {formatBytes(settings.db_size_bytes)}
                      </span>
                    </div>
                    <p
                      title={settings.db_path}
                      className="mt-1.5 truncate font-mono text-[11.5px] leading-5 text-muted"
                    >
                      {settings.db_path}
                    </p>
                    <div className="mt-3 flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
                      <button
                        type="button"
                        onClick={() => void handleOpenFolder()}
                        disabled={openingFolder}
                        className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-hairline bg-white/[0.04] px-2.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:opacity-60"
                      >
                        {openingFolder ? (
                          <SpinnerIcon className="size-3 animate-spin" />
                        ) : (
                          <FolderIcon className="size-3.5 opacity-75" />
                        )}
                        Open Folder
                      </button>
                      {folderError ? (
                        <span role="alert" className="text-[11.5px] leading-4 text-rose-300/90">
                          {folderError}
                        </span>
                      ) : null}
                    </div>
                  </div>

                  <div className="border-t border-hairline bg-black/15 px-4 py-3.5">
                    {confirmingClear ? (
                      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                        <p className="min-w-0 flex-1 basis-[200px] text-xs leading-5 text-amber-100/85">
                          Delete all recorded traffic history and cached icons? This can’t be
                          undone.
                        </p>
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            onClick={() => void handleConfirmClear()}
                            disabled={clearing}
                            className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-rose-400/40 bg-rose-500/20 px-2.5 text-xs font-medium text-rose-100 transition-colors hover:bg-rose-500/30 focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-400/40 disabled:opacity-60"
                          >
                            {clearing ? (
                              <SpinnerIcon className="size-3 animate-spin" />
                            ) : null}
                            {clearing ? "Clearing…" : "Confirm Clear"}
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setConfirmingClear(false);
                              setClearError(null);
                            }}
                            disabled={clearing}
                            className="inline-flex h-7 items-center rounded-lg border border-hairline px-2.5 text-xs font-medium text-slate-300 transition-colors hover:bg-white/[0.05] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:opacity-60"
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    ) : (
                      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
                        <div className="min-w-0">
                          <p className="text-xs leading-5 text-muted">
                            Clear recorded traffic history for every app and range.
                          </p>
                          {historyCleared ? (
                            <p
                              role="status"
                              className="mt-0.5 text-[11.5px] leading-4 text-emerald-300/85"
                            >
                              History cleared.
                            </p>
                          ) : null}
                        </div>
                        <button
                          type="button"
                          onClick={() => {
                            setConfirmingClear(true);
                            setHistoryCleared(false);
                            setClearError(null);
                          }}
                          className="inline-flex h-7 shrink-0 items-center rounded-lg border border-rose-400/25 bg-rose-500/[0.08] px-2.5 text-xs font-medium text-rose-200 transition-colors hover:border-rose-400/40 hover:bg-rose-500/[0.15] focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-400/40"
                        >
                          Clear History
                        </button>
                      </div>
                    )}
                    {clearError ? (
                      <p role="alert" className="mt-2 text-[11.5px] leading-4 text-rose-300/90">
                        {clearError}
                      </p>
                    ) : null}
                  </div>
                </div>

                {!settings.is_admin ? (
                  <p className="mt-2.5 flex items-start gap-1.5 text-[11.5px] leading-4 text-muted">
                    <ShieldIcon className="mt-px size-3 shrink-0 text-warn/80" />
                    <span>
                      Startup changes need an elevated session. Use “Restart as Administrator” to
                      enable them.
                    </span>
                  </p>
                ) : null}
              </section>

              <section ref={updatesSectionRef} aria-labelledby="settings-updates-heading">
                <h3
                  id="settings-updates-heading"
                  ref={updatesHeadingRef}
                  tabIndex={-1}
                  className="text-[11px] font-medium uppercase tracking-[0.1em] text-muted outline-none"
                >
                  Updates
                </h3>
                <div className="mt-2.5 overflow-hidden rounded-xl border border-hairline bg-white/[0.02]">
                  <div className="flex items-center justify-between gap-3 px-4 py-3.5">
                    <div className="min-w-0">
                      <p className="text-[13px] font-medium text-ink">NetWatch</p>
                      <p className="mt-0.5 text-xs text-muted">
                        Current version{" "}
                        <span className="tabular-nums text-slate-300">
                          {updater.currentVersion ?? "Unknown"}
                        </span>
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => void updater.checkForUpdates()}
                      disabled={updateChecking || updateBusy}
                      aria-busy={updateChecking}
                      className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-lg border border-hairline bg-white/[0.04] px-2.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:cursor-not-allowed disabled:opacity-55"
                    >
                      {updateChecking ? <SpinnerIcon className="size-3 animate-spin" /> : null}
                      {updateChecking ? "Checking…" : "Check for Updates"}
                    </button>
                  </div>

                  {updateState.phase === "idle" ? (
                    <div className="border-t border-hairline px-4 py-3.5">
                      <p className="text-xs leading-5 text-muted">
                        Updates are fetched from GitHub Releases and verified before installation.
                      </p>
                    </div>
                  ) : null}

                  {updateState.phase === "checking" ? (
                    <div className="border-t border-hairline px-4 py-3.5">
                      <p role="status" className="text-xs leading-5 text-muted">
                        Checking GitHub Releases for updates…
                      </p>
                    </div>
                  ) : null}

                  {updateState.phase === "up-to-date" ? (
                    <div className="border-t border-hairline px-4 py-3.5">
                      <p role="status" className="flex items-center gap-2 text-xs text-muted">
                        <span
                          className="size-1.5 rounded-full bg-emerald-400/80"
                          aria-hidden="true"
                        />
                        {"You're up to date"}
                      </p>
                    </div>
                  ) : null}

                  {updateState.phase === "available" ? (
                    <div className="border-t border-sky-400/15 bg-sky-400/[0.05] px-4 py-3.5">
                      <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                        <p className="text-[13px] font-medium text-sky-100">
                          NetWatch v{updateState.version} is available
                        </p>
                        {releaseDate ? (
                          <span className="text-[11px] text-slate-400">{releaseDate}</span>
                        ) : null}
                      </div>
                      {updateState.notes ? (
                        <div className="mt-2 max-h-28 overflow-y-auto whitespace-pre-wrap pr-1 text-xs leading-5 text-slate-300/85">
                          {updateState.notes}
                        </div>
                      ) : null}
                      <button
                        type="button"
                        onClick={() => void updater.downloadAndInstall()}
                        className="mt-3 inline-flex h-8 items-center rounded-lg border border-sky-400/40 bg-sky-400/20 px-3 text-xs font-medium text-sky-50 transition-colors hover:bg-sky-400/30 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
                      >
                        Download &amp; Install v{updateState.version}
                      </button>
                    </div>
                  ) : null}

                  {updateState.phase === "downloading" ? (
                    <div className="border-t border-hairline px-4 py-3.5">
                      <div className="flex items-baseline justify-between gap-3">
                        <span className="text-xs font-medium text-slate-200">
                          Downloading v{updateState.version}…
                        </span>
                        <span className="shrink-0 text-[11.5px] tabular-nums text-muted">
                          {formatBytes(updateState.downloadedBytes)}
                          {updateState.totalBytes > 0
                            ? ` of ${formatBytes(updateState.totalBytes)}`
                            : ""}
                          {" · "}
                          {updateState.percent}%
                        </span>
                      </div>
                      <div
                        role="progressbar"
                        aria-label={`Downloading NetWatch v${updateState.version}`}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-valuenow={updateState.percent}
                        className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-white/[0.07]"
                      >
                        <div
                          className="h-full rounded-full bg-sky-400 transition-[width] duration-150 ease-out"
                          style={{ width: `${updateState.percent}%` }}
                        />
                      </div>
                      <p className="mt-2 text-[11px] leading-4 text-muted">
                        Monitoring continues while the update downloads.
                      </p>
                    </div>
                  ) : null}

                  {updateState.phase === "installing" ? (
                    <div className="border-t border-hairline px-4 py-3.5">
                      <p
                        role="status"
                        className="flex items-center gap-2 text-xs leading-5 text-slate-200"
                      >
                        <SpinnerIcon className="size-3.5 shrink-0 animate-spin text-sky-300" />
                        Finishing up and installing update…
                      </p>
                    </div>
                  ) : null}

                  {updateState.phase === "error" ? (
                    <div className="border-t border-rose-400/15 bg-rose-500/[0.04] px-4 py-3.5">
                      <p role="alert" className="break-words text-xs leading-5 text-rose-200/90">
                        {updateState.message}
                      </p>
                      <button
                        type="button"
                        onClick={() => void updater.checkForUpdates()}
                        disabled={updateChecking || updateBusy}
                        className="mt-2 inline-flex h-7 items-center rounded-lg border border-hairline bg-white/[0.04] px-2.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:opacity-60"
                      >
                        Try Again
                      </button>
                    </div>
                  ) : null}
                </div>
              </section>
            </div>

            <div className="flex shrink-0 items-center justify-between gap-3 border-t border-hairline px-5 py-3.5">
              <span className="text-[11px] text-muted">
                {updater.currentVersion ? `NetWatch ${updater.currentVersion}` : "NetWatch"}
              </span>
              <button
                type="button"
                onClick={onClose}
                disabled={busy}
                className="inline-flex h-8 items-center rounded-lg border border-hairline bg-white/[0.05] px-3.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.08] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 disabled:opacity-60"
              >
                Done
              </button>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}

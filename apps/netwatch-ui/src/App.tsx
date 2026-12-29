import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { AdminNotice } from "./components/AdminNotice";
import { AppTable } from "./components/AppTable";
import { Header } from "./components/Header";
import { HistoryChart } from "./components/HistoryChart";
import { HistoryKpis, LiveKpis } from "./components/KpiCards";
import { LiveChart } from "./components/LiveChart";
import { LiveUnavailable } from "./components/LiveUnavailable";
import { SettingsModal } from "./components/SettingsModal";
import { NetWatchMark } from "./components/icons";
import { useUpdater } from "./hooks/useUpdater";
import {
  getHistoryApps,
  getHistoryTimeline,
  getLiveSnapshot,
  getStatus,
  onTrafficTick,
  restartAsAdmin,
} from "./lib/backend";
import { errorMessage } from "./lib/errors";
import { clearIconCache } from "./lib/iconCache";
import {
  DEFAULT_HISTORY_SORT,
  DEFAULT_LIVE_SORT,
  filterRows,
  internetShares,
  nextSort,
  rowsFromHistory,
  rowsFromLive,
  sortRows,
  type SortState,
  type SortableColumn,
} from "./lib/rows";
import { LIVE_WINDOW_SECONDS } from "./lib/series";
import type {
  AppStatus,
  HistoryAppRecord,
  HistoryRange,
  LiveAppSnapshot,
  SpeedPoint,
  TimelineBucket,
  ViewTab,
} from "./types";

function BootShell({ children }: { children: ReactNode }) {
  return (
    <div className="flex h-screen items-center justify-center bg-canvas px-6 text-ink">
      <div className="w-full max-w-sm text-center">
        <NetWatchMark className="mx-auto size-12" />
        <h1 className="mt-5 text-lg font-semibold tracking-[-0.01em]">NetWatch</h1>
        {children}
      </div>
    </div>
  );
}

export default function App() {
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [tab, setTab] = useState<ViewTab>("history");
  const [noticeDismissed, setNoticeDismissed] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsFocusUpdates, setSettingsFocusUpdates] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [restartMessage, setRestartMessage] = useState<string | null>(null);
  const updater = useUpdater();

  // Live data (rolling 60s window of speed samples plus latest app snapshots).
  const [livePoints, setLivePoints] = useState<SpeedPoint[]>([]);
  const [liveApps, setLiveApps] = useState<LiveAppSnapshot[]>([]);

  // History data for the selected range.
  const [range, setRange] = useState<HistoryRange>("today");
  const [historyApps, setHistoryApps] = useState<HistoryAppRecord[]>([]);
  const [timeline, setTimeline] = useState<TimelineBucket[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [settledRange, setSettledRange] = useState<HistoryRange | null>(null);
  // Bumped after Clear History so the active History view reloads immediately.
  const [historyVersion, setHistoryVersion] = useState(0);

  // Table view state shared across refreshes so live ticks never reset it.
  const [search, setSearch] = useState("");
  const [showLocalOnly, setShowLocalOnly] = useState(false);
  const [liveSort, setLiveSort] = useState<SortState>({ ...DEFAULT_LIVE_SORT });
  const [historySort, setHistorySort] = useState<SortState>({ ...DEFAULT_HISTORY_SORT });

  const historyRequestRef = useRef(0);
  const mainRef = useRef<HTMLElement | null>(null);

  const bootstrap = useCallback(async () => {
    setBootError(null);
    try {
      const next = await getStatus();
      setStatus(next);
      setLivePoints(next.speed_history);
      setTab(next.is_live ? "live" : "history");
      if (next.is_live) {
        try {
          setLiveApps(await getLiveSnapshot());
        } catch {
          // Non-fatal: the 1s ticker will populate app rows shortly.
        }
      }
    } catch (error) {
      setBootError(errorMessage(error));
    }
  }, []);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  // Subscribe to live ticks once the backend reports live capture.
  useEffect(() => {
    if (!status?.is_live) return;
    let disposed = false;
    let unlisten: UnlistenFn | null = null;

    void onTrafficTick((payload) => {
      setLiveApps(payload.apps);
      setStatus((previous) =>
        previous
          ? {
              ...previous,
              vpn_active: payload.vpn_active,
              vpn_adapters: payload.vpn_adapters,
            }
          : previous,
      );
      setLivePoints((previous) => {
        const next = [...previous, payload.point];
        return next.length > LIVE_WINDOW_SECONDS
          ? next.slice(next.length - LIVE_WINDOW_SECONDS)
          : next;
      });
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((error) => {
        console.error("NetWatch: failed to subscribe to traffic-tick", error);
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [status?.is_live]);

  const loadHistory = useCallback(async (target: HistoryRange) => {
    const requestId = ++historyRequestRef.current;
    setHistoryLoading(true);
    setHistoryError(null);
    try {
      const [apps, buckets] = await Promise.all([
        getHistoryApps(target),
        getHistoryTimeline(target),
      ]);
      if (historyRequestRef.current !== requestId) return;
      setHistoryApps(apps);
      setTimeline(buckets);
      setSettledRange(target);
    } catch (error) {
      if (historyRequestRef.current !== requestId) return;
      setHistoryApps([]);
      setTimeline([]);
      setHistoryError(errorMessage(error));
      setSettledRange(target);
    } finally {
      if (historyRequestRef.current === requestId) setHistoryLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!status || tab !== "history") return;
    void loadHistory(range);
  }, [status, tab, range, historyVersion, loadHistory]);

  const handleHistoryCleared = useCallback(() => {
    // Stored icon blobs were deleted with the apps table; drop the in-memory
    // cache so a future record for the same executable fetches a fresh icon.
    clearIconCache();
    setHistoryVersion((version) => version + 1);
  }, []);

  const handleRestartAsAdmin = useCallback(async () => {
    if (restarting) return;
    setRestarting(true);
    setRestartMessage(null);
    try {
      const launched = await restartAsAdmin();
      if (launched) {
        // The backend is shutting this instance down while the elevated copy
        // starts; keep the pending state until the window closes.
        setRestartMessage("Restarting with Administrator privileges…");
      } else {
        setRestartMessage(
          "Administrator restart was cancelled. NetWatch is still running without elevation.",
        );
        setRestarting(false);
      }
    } catch (error) {
      setRestartMessage(errorMessage(error));
      setRestarting(false);
    }
  }, [restarting]);

  const liveRows = useMemo(() => rowsFromLive(liveApps), [liveApps]);
  const historyRows = useMemo(() => rowsFromHistory(historyApps), [historyApps]);

  const historyPending = historyLoading || settledRange !== range;
  const isLive = status?.is_live === true;
  const baseRows = tab === "live" ? liveRows : historyRows;
  const activeSort = tab === "live" ? liveSort : historySort;

  const visibleRows = useMemo(() => {
    if (tab === "live" && !isLive) return [];
    return sortRows(filterRows(baseRows, search, showLocalOnly), activeSort, tab);
  }, [tab, isLive, baseRows, search, showLocalOnly, activeSort]);

  const shares = useMemo(() => internetShares(baseRows), [baseRows]);

  const handleTabChange = (next: ViewTab) => {
    if (next === tab) return;
    setTab(next);
    mainRef.current?.scrollTo({ top: 0 });
  };

  const handleSortColumn = (column: SortableColumn) => {
    if (tab === "live") setLiveSort((current) => nextSort(current, column));
    else setHistorySort((current) => nextSort(current, column));
  };

  const clearFilters = () => {
    setSearch("");
    setShowLocalOnly(false);
  };

  const openSettings = () => {
    setSettingsFocusUpdates(false);
    setSettingsOpen(true);
  };

  const openUpdateSettings = () => {
    setSettingsFocusUpdates(true);
    setSettingsOpen(true);
  };

  const availableUpdateVersion =
    updater.state.phase === "available" ? updater.state.version : null;

  if (bootError) {
    return (
      <BootShell>
        <p className="mt-2 text-[13px] leading-6 text-muted">
          Couldn’t reach the NetWatch backend.
        </p>
        <p className="mt-1 break-words text-xs leading-5 text-rose-300/80">{bootError}</p>
        <button
          type="button"
          onClick={() => void bootstrap()}
          className="mt-5 inline-flex h-8 items-center rounded-lg border border-hairline bg-white/[0.04] px-3.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
        >
          Try again
        </button>
      </BootShell>
    );
  }

  if (!status) {
    return (
      <BootShell>
        <p className="mt-2 animate-pulse-soft text-[13px] text-muted">Starting monitor…</p>
      </BootShell>
    );
  }

  const liveNotice =
    status.live_error ??
    "Live capture requires running NetWatch as Administrator. Historical usage remains available.";

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-canvas text-ink">
      <Header
        status={status}
        tab={tab}
        updateVersion={availableUpdateVersion}
        onOpenUpdates={openUpdateSettings}
        onTabChange={handleTabChange}
        onOpenSettings={openSettings}
      />

      {!status.is_live && !noticeDismissed ? (
        <AdminNotice
          message={liveNotice}
          onDismiss={() => setNoticeDismissed(true)}
          onRestartAsAdmin={() => void handleRestartAsAdmin()}
          restarting={restarting}
          restartMessage={restartMessage}
        />
      ) : null}

      <main ref={mainRef} className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-[1180px] space-y-4 px-5 py-5 sm:px-8 sm:py-6">
          {tab === "live" ? (
            status.is_live ? (
              <>
                <LiveKpis rows={liveRows} points={livePoints} />
                <LiveChart points={livePoints} />
                <AppTable
                  mode="live"
                  visibleRows={visibleRows}
                  totalCount={liveRows.length}
                  shares={shares}
                  search={search}
                  onSearchChange={setSearch}
                  showLocalOnly={showLocalOnly}
                  onShowLocalOnlyChange={setShowLocalOnly}
                  sort={activeSort}
                  onSortColumn={handleSortColumn}
                  loading={false}
                  emptyMessage="No live traffic captured yet."
                  onClearFilters={clearFilters}
                />
              </>
            ) : (
              <LiveUnavailable
                reason={status.live_error}
                onViewHistory={() => handleTabChange("history")}
              />
            )
          ) : (
            <>
              <HistoryKpis rows={historyRows} loading={historyPending} />
              <HistoryChart
                range={range}
                onRangeChange={setRange}
                buckets={timeline}
                loading={historyPending}
                error={historyError}
                onRetry={() => void loadHistory(range)}
              />
              <AppTable
                mode="history"
                visibleRows={visibleRows}
                totalCount={historyRows.length}
                shares={shares}
                search={search}
                onSearchChange={setSearch}
                showLocalOnly={showLocalOnly}
                onShowLocalOnlyChange={setShowLocalOnly}
                sort={activeSort}
                onSortColumn={handleSortColumn}
                loading={historyPending}
                emptyMessage="No history recorded for this range yet."
                onClearFilters={clearFilters}
              />
            </>
          )}
        </div>
      </main>

      {settingsOpen ? (
        <SettingsModal
          updater={updater}
          focusUpdates={settingsFocusUpdates}
          onClose={() => setSettingsOpen(false)}
          onHistoryCleared={handleHistoryCleared}
        />
      ) : null}
    </div>
  );
}

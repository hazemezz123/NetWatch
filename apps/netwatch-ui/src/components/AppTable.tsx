import { useAppIcons } from "../hooks/useAppIcons";
import { formatBytes, formatCount, formatSpeed } from "../lib/format";
import {
  hasVpnTraffic,
  shareBarPercent,
  totalExternal,
  totalInternet,
  totalLocal,
  totalVpn,
  type AppRow,
  type SortState,
  type SortableColumn,
} from "../lib/rows";
import type { ViewMode } from "../types";
import { AppIcon } from "./AppIcon";
import { ChevronDownIcon, CloseIcon, SearchIcon } from "./icons";

const COLUMNS: {
  key: SortableColumn;
  label: string;
  align: "left" | "right";
  dotClass?: string;
}[] = [
  { key: "app", label: "App", align: "left" },
  { key: "down", label: "Down", align: "right", dotClass: "bg-down" },
  { key: "up", label: "Up", align: "right", dotClass: "bg-up" },
  { key: "totalInternet", label: "Total Internet", align: "right" },
  { key: "local", label: "Local", align: "right" },
];

export function AppTable({
  mode,
  visibleRows,
  totalCount,
  shares,
  search,
  onSearchChange,
  showLocalOnly,
  onShowLocalOnlyChange,
  sort,
  onSortColumn,
  loading,
  emptyMessage,
  onClearFilters,
}: {
  mode: ViewMode;
  visibleRows: AppRow[];
  totalCount: number;
  shares: Map<string, number>;
  search: string;
  onSearchChange: (value: string) => void;
  showLocalOnly: boolean;
  onShowLocalOnlyChange: (value: boolean) => void;
  sort: SortState;
  onSortColumn: (column: SortableColumn) => void;
  loading: boolean;
  emptyMessage: string;
  onClearFilters: () => void;
}) {
  const iconFor = useAppIcons(visibleRows);
  const filtered = visibleRows.length !== totalCount;
  const filtersActive = search.trim() !== "" || showLocalOnly;

  const countLabel =
    totalCount === 0
      ? "No apps"
      : filtered
        ? `${formatCount(visibleRows.length)} of ${formatCount(totalCount)} apps`
        : `${formatCount(totalCount)} ${totalCount === 1 ? "app" : "apps"}`;

  return (
    <section className="rounded-xl border border-hairline bg-card">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3 px-5 pb-4 pt-4">
        <div className="flex items-baseline gap-2.5">
          <h2 className="text-[13px] font-medium text-slate-200">Applications</h2>
          <span className="text-xs text-muted tabular-nums">{countLabel}</span>
        </div>

        <div className="ml-auto flex flex-wrap items-center gap-x-4 gap-y-2">
          <div className="relative">
            <SearchIcon className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
            <input
              type="text"
              value={search}
              onChange={(event) => onSearchChange(event.target.value)}
              placeholder="Search name or path"
              aria-label="Search applications"
              spellCheck={false}
              autoComplete="off"
              className="h-8 w-[218px] rounded-lg border border-hairline bg-white/[0.03] pl-8 pr-7 text-[12.5px] text-ink outline-none transition-colors placeholder:text-[#5f6a7a] focus:border-sky-400/40 focus:bg-white/[0.05]"
            />
            {search !== "" ? (
              <button
                type="button"
                onClick={() => onSearchChange("")}
                aria-label="Clear search"
                className="absolute right-1.5 top-1/2 inline-flex size-5 -translate-y-1/2 items-center justify-center rounded text-muted transition-colors hover:text-slate-200 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
              >
                <CloseIcon className="size-3" />
              </button>
            ) : null}
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={showLocalOnly}
            onClick={() => onShowLocalOnlyChange(!showLocalOnly)}
            className="inline-flex items-center gap-2 rounded-md text-xs text-muted transition-colors hover:text-slate-300 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
          >
            <span
              aria-hidden="true"
              className={`relative inline-flex h-[18px] w-8 shrink-0 items-center rounded-full border transition-colors ${
                showLocalOnly ? "border-sky-400/50 bg-sky-400/25" : "border-hairline bg-white/[0.05]"
              }`}
            >
              <span
                className={`block size-3 rounded-full transition-transform duration-150 ${
                  showLocalOnly ? "translate-x-4 bg-sky-300" : "translate-x-0.5 bg-slate-400"
                }`}
              />
            </span>
            Show local-only apps
          </button>
        </div>
      </div>

      <div className="overflow-x-auto">
        <table className="w-full min-w-[620px] table-fixed border-collapse text-left">
          <colgroup>
            <col />
            <col className="w-[94px]" />
            <col className="w-[94px]" />
            <col className="w-[148px]" />
            <col className="w-[104px]" />
          </colgroup>
          <thead>
            <tr className="border-y border-hairline bg-white/[0.015]">
              {COLUMNS.map((column) => {
                const active = sort.key === column.key;
                const ariaSort = active
                  ? sort.dir === "asc"
                    ? "ascending"
                    : "descending"
                  : "none";
                return (
                  <th
                    key={column.key}
                    scope="col"
                    aria-sort={ariaSort}
                    className={`px-4 py-2 text-[11px] font-medium uppercase tracking-[0.08em] first:pl-5 last:pr-5 ${
                      column.align === "right" ? "text-right" : "text-left"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => onSortColumn(column.key)}
                      title={`Sort by ${column.label}`}
                      className={`group inline-flex items-center gap-1.5 rounded-sm uppercase tracking-[0.08em] transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 ${
                        active ? "text-slate-200" : "text-muted hover:text-slate-300"
                      }`}
                    >
                      {column.dotClass ? (
                        <span className={`size-1.5 rounded-full ${column.dotClass}`} aria-hidden="true" />
                      ) : null}
                      {column.label}
                      <ChevronDownIcon
                        className={`size-3 transition-all ${
                          active
                            ? `opacity-80 ${sort.dir === "asc" ? "rotate-180" : ""}`
                            : "opacity-0 group-hover:opacity-40"
                        }`}
                      />
                    </button>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody className={loading ? "opacity-60 transition-opacity" : "transition-opacity"}>
            {visibleRows.map((row) => {
              const share = shares.get(row.key) ?? 0;
              const sharePercent = shareBarPercent(share);
              const directTotal = totalInternet(row);
              const vpnTotal = totalVpn(row);
              const externalTotal = totalExternal(row);
              const totalTooltip = `Total Internet: ${formatBytes(externalTotal)}\nDirect: ${formatBytes(directTotal)}\nVia VPN: ${formatBytes(vpnTotal)}`;
              return (
                <tr
                  key={row.key}
                  className="border-b border-white/[0.045] transition-colors last:border-b-0 hover:bg-white/[0.02]"
                >
                  <td className="px-4 py-2.5 pl-5" title={row.exePath}>
                    <div className="flex min-w-0 items-center gap-2.5">
                      <AppIcon name={row.name} dataUri={iconFor(row.key)} />
                      <span className="truncate text-[13px] font-medium text-ink">{row.name}</span>
                      {hasVpnTraffic(row) ? (
                        <span
                          title="Includes traffic tunneled through a VPN adapter"
                          className="inline-flex shrink-0 items-center rounded border border-sky-400/25 bg-sky-400/[0.08] px-1.5 py-px text-[10px] font-medium uppercase tracking-[0.06em] text-sky-300"
                        >
                          VPN
                        </span>
                      ) : null}
                    </div>
                  </td>
                  <td className="whitespace-nowrap px-4 py-2.5 text-right text-[12.5px] text-slate-200 tabular-nums">
                    {mode === "live"
                      ? formatSpeed(row.rxSpeedBps + row.vpnRxSpeedBps)
                      : formatBytes(row.internetRx + row.vpnRx)}
                  </td>
                  <td className="whitespace-nowrap px-4 py-2.5 text-right text-[12.5px] text-slate-200 tabular-nums">
                    {mode === "live"
                      ? formatSpeed(row.txSpeedBps + row.vpnTxSpeedBps)
                      : formatBytes(row.internetTx + row.vpnTx)}
                  </td>
                  <td className="whitespace-nowrap px-4 py-2.5 text-right">
                    <div className="flex flex-col items-end gap-1">
                      <span
                        className="text-[12.5px] font-medium text-ink tabular-nums"
                        title={totalTooltip}
                      >
                        {formatBytes(externalTotal)}
                      </span>
                      <span
                        aria-hidden="true"
                        className="block h-[3px] w-14 overflow-hidden rounded-full bg-white/[0.06]"
                      >
                        <span
                          className="block h-full rounded-full bg-gradient-to-r from-down to-up"
                          style={{ width: `${sharePercent}%` }}
                        />
                      </span>
                    </div>
                  </td>
                  <td className="whitespace-nowrap px-4 py-2.5 pr-5 text-right text-[12.5px] text-muted tabular-nums">
                    {formatBytes(totalLocal(row))}
                  </td>
                </tr>
              );
            })}

            {visibleRows.length === 0 ? (
              <tr>
                <td colSpan={5} className="px-5 py-12 text-center">
                  {loading ? (
                    <p className="animate-pulse-soft text-[13px] text-muted">Loading applications…</p>
                  ) : totalCount === 0 ? (
                    <p className="text-[13px] text-muted">{emptyMessage}</p>
                  ) : (
                    <>
                      <p className="text-[13px] text-muted">
                        No apps match your search or filter.
                      </p>
                      {filtersActive ? (
                        <button
                          type="button"
                          onClick={onClearFilters}
                          className="mt-2 rounded-md border border-hairline px-2.5 py-1 text-xs text-slate-200 transition-colors hover:bg-white/[0.05] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
                        >
                          Clear filters
                        </button>
                      ) : null}
                    </>
                  )}
                </td>
              </tr>
            ) : null}
          </tbody>
        </table>
      </div>
      <p className="border-t border-hairline px-5 py-2.5 text-[11px] leading-4 text-muted">
        App rows combine direct and VPN-tunneled traffic. Dashboard totals, charts, and the tray
        tooltip count direct Internet only so encapsulated VPN traffic is not counted twice.
      </p>
    </section>
  );
}

import { useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useElementWidth } from "../hooks/useElementWidth";
import { formatBytes } from "../lib/format";
import { barLabelIndices, groupTimeline, type HistoryBar } from "../lib/history";
import { niceCeil } from "../lib/scale";
import type { HistoryRange, TimelineBucket } from "../types";
import { TooltipRow } from "./chartBits";

const CHART_HEIGHT = 232;
const PADDING = { left: 58, right: 14, top: 14, bottom: 26 };
const TOOLTIP_WIDTH = 178;
const TICK_DIVISIONS = 4;

const RANGE_OPTIONS: { value: HistoryRange; label: string; description: string }[] = [
  { value: "today", label: "Today", description: "by hour" },
  { value: "7d", label: "7 Days", description: "last 7 days" },
  { value: "30d", label: "30 Days", description: "last 30 days" },
  { value: "all", label: "All Time", description: "all recorded days" },
];

interface Geometry {
  left: number;
  right: number;
  top: number;
  bottom: number;
  plotWidth: number;
  plotHeight: number;
  yMax: number;
  yTicks: { y: number; value: number }[];
  slotWidth: number;
  barWidth: number;
  hasData: boolean;
}

function computeGeometry(bars: HistoryBar[], width: number): Geometry {
  const left = PADDING.left;
  const right = Math.max(left + 10, width - PADDING.right);
  const top = PADDING.top;
  const bottom = CHART_HEIGHT - PADDING.bottom;
  const plotWidth = right - left;
  const plotHeight = bottom - top;

  let maxTotal = 0;
  for (const bar of bars) maxTotal = Math.max(maxTotal, bar.totalInternet);
  const yMax = niceCeil(maxTotal);
  const slotWidth = bars.length > 0 ? plotWidth / bars.length : plotWidth;
  const barWidth = Math.max(2, Math.min(26, slotWidth * 0.62));

  const yTicks: { y: number; value: number }[] = [];
  if (yMax > 0) {
    for (let i = 0; i <= TICK_DIVISIONS; i += 1) {
      yTicks.push({
        y: bottom - (i / TICK_DIVISIONS) * plotHeight,
        value: (yMax * i) / TICK_DIVISIONS,
      });
    }
  }

  return {
    left,
    right,
    top,
    bottom,
    plotWidth,
    plotHeight,
    yMax,
    yTicks,
    slotWidth,
    barWidth,
    hasData: yMax > 0 && bars.length > 0,
  };
}

function round2(value: number): number {
  return Math.round(value * 100) / 100;
}

/** Closed bar shape with rounded top corners and a square base. */
function topRoundedBarPath(x: number, y: number, w: number, h: number, radius: number): string {
  if (h <= 0 || w <= 0) return "";
  const r = Math.max(0, Math.min(radius, w / 2, h));
  const x0 = round2(x);
  const y0 = round2(y);
  const x1 = round2(x + w);
  const y1 = round2(y + h);
  if (r === 0) return `M ${x0} ${y0} L ${x1} ${y0} L ${x1} ${y1} L ${x0} ${y1} Z`;
  return [
    `M ${x0} ${y1}`,
    `L ${x0} ${round2(y + r)}`,
    `Q ${x0} ${y0} ${round2(x + r)} ${y0}`,
    `L ${round2(x + w - r)} ${y0}`,
    `Q ${x1} ${y0} ${x1} ${round2(y + r)}`,
    `L ${x1} ${y1}`,
    "Z",
  ].join(" ");
}

export function HistoryChart({
  range,
  onRangeChange,
  buckets,
  loading,
  error,
  onRetry,
}: {
  range: HistoryRange;
  onRangeChange: (range: HistoryRange) => void;
  buckets: TimelineBucket[];
  loading: boolean;
  error: string | null;
  onRetry: () => void;
}) {
  const [containerRef, width] = useElementWidth<HTMLDivElement>();
  const [hoverIndex, setHoverIndex] = useState<number | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const bars = useMemo(() => groupTimeline(buckets, range), [buckets, range]);
  const geometry = useMemo(() => computeGeometry(bars, width), [bars, width]);
  const activeRange = RANGE_OPTIONS.find((option) => option.value === range) ?? RANGE_OPTIONS[0]!;

  const hoveredBar =
    hoverIndex !== null && hoverIndex >= 0 && hoverIndex < bars.length ? bars[hoverIndex]! : null;

  const handlePointerMove = (event: ReactPointerEvent<SVGSVGElement>) => {
    const svg = svgRef.current;
    if (!svg || !geometry.hasData || bars.length === 0) return;
    const rect = svg.getBoundingClientRect();
    const x = event.clientX - rect.left;
    if (x < geometry.left || x > geometry.right) {
      setHoverIndex(null);
      return;
    }
    const index = Math.min(
      bars.length - 1,
      Math.max(0, Math.floor((x - geometry.left) / geometry.slotWidth)),
    );
    setHoverIndex(index);
  };

  const maxLabels = Math.max(2, Math.floor(geometry.plotWidth / 64));
  const labelIndices = new Set(barLabelIndices(bars.length, maxLabels));

  let tooltipLeft = 8;
  if (hoveredBar && hoverIndex !== null) {
    const center = geometry.left + (hoverIndex + 0.5) * geometry.slotWidth;
    const gap = 14;
    let left = center + gap;
    if (left + TOOLTIP_WIDTH + 8 > width) left = center - TOOLTIP_WIDTH - gap;
    tooltipLeft = Math.max(8, Math.min(left, Math.max(8, width - TOOLTIP_WIDTH - 8)));
  }

  return (
    <section className="rounded-xl border border-hairline bg-card p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
        <div>
          <h2 className="text-[13px] font-medium text-slate-200">Traffic history</h2>
          <p className="mt-0.5 text-xs text-muted">Internet traffic · {activeRange.description}</p>
        </div>
        <div
          role="group"
          aria-label="History range"
          className="inline-flex items-center rounded-lg border border-hairline bg-white/[0.03] p-0.5"
        >
          {RANGE_OPTIONS.map((option) => {
            const active = option.value === range;
            return (
              <button
                key={option.value}
                type="button"
                aria-pressed={active}
                onClick={() => onRangeChange(option.value)}
                className={`h-7 rounded-[7px] px-2.5 text-xs font-medium transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 ${
                  active
                    ? "bg-white/[0.09] text-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.05)]"
                    : "text-muted hover:text-slate-200"
                }`}
              >
                {option.label}
              </button>
            );
          })}
        </div>
      </div>

      <div ref={containerRef} className="relative mt-3" style={{ height: CHART_HEIGHT }}>
        {error ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-[13px] text-muted">
            <p className="max-w-md text-rose-300/90">Couldn’t load history: {error}</p>
            <button
              type="button"
              onClick={onRetry}
              className="rounded-md border border-hairline px-2.5 py-1 text-xs text-slate-200 transition-colors hover:bg-white/[0.05] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
            >
              Retry
            </button>
          </div>
        ) : width > 0 && geometry.hasData ? (
          <>
            <svg
              ref={svgRef}
              width={width}
              height={CHART_HEIGHT}
              className={`block select-none transition-opacity duration-200 ${loading ? "opacity-50" : ""}`}
              role="img"
              aria-label={`Internet download and upload traffic ${activeRange.description}`}
              onPointerMove={handlePointerMove}
              onPointerLeave={() => setHoverIndex(null)}
            >
              {geometry.yTicks.map((tick, index) => (
                <g key={index}>
                  <line
                    x1={geometry.left}
                    x2={geometry.right}
                    y1={tick.y}
                    y2={tick.y}
                    stroke={index === 0 ? "rgba(255,255,255,0.10)" : "rgba(255,255,255,0.05)"}
                    strokeDasharray={index === 0 ? undefined : "2 4"}
                  />
                  <text
                    x={geometry.left - 10}
                    y={tick.y}
                    textAnchor="end"
                    dominantBaseline="middle"
                    fontSize={10.5}
                    fill="#8b95a5"
                    style={{ fontVariantNumeric: "tabular-nums" }}
                  >
                    {formatBytes(tick.value)}
                  </text>
                </g>
              ))}

              {bars.map((bar, index) => {
                const hovered = index === hoverIndex;
                const slotX = geometry.left + index * geometry.slotWidth;
                const x = slotX + (geometry.slotWidth - geometry.barWidth) / 2;
                const downH = (bar.internetRx / geometry.yMax) * geometry.plotHeight;
                const upH = (bar.internetTx / geometry.yMax) * geometry.plotHeight;
                const totalH = downH + upH;
                const radius = Math.min(3, geometry.barWidth / 2);
                const opacity = hovered ? 1 : 0.86;

                return (
                  <g key={bar.key}>
                    {hovered ? (
                      <rect
                        x={slotX + 1}
                        y={geometry.top}
                        width={Math.max(0, geometry.slotWidth - 2)}
                        height={geometry.plotHeight}
                        rx={4}
                        fill="rgba(255,255,255,0.035)"
                      />
                    ) : null}

                    {downH > 0 && upH > 0 ? (
                      <rect
                        x={round2(x)}
                        y={round2(geometry.bottom - downH)}
                        width={round2(geometry.barWidth)}
                        height={round2(downH)}
                        fill="#38bdf8"
                        fillOpacity={opacity}
                      />
                    ) : null}
                    {downH > 0 && upH <= 0 ? (
                      <path
                        d={topRoundedBarPath(x, geometry.bottom - downH, geometry.barWidth, downH, radius)}
                        fill="#38bdf8"
                        fillOpacity={opacity}
                      />
                    ) : null}
                    {upH > 0 ? (
                      <path
                        d={topRoundedBarPath(x, geometry.bottom - totalH, geometry.barWidth, upH, radius)}
                        fill="#a78bfa"
                        fillOpacity={opacity}
                      />
                    ) : null}
                  </g>
                );
              })}

              {bars.map((bar, index) => {
                if (!labelIndices.has(index)) return null;
                const center = geometry.left + (index + 0.5) * geometry.slotWidth;
                const isLast = index === bars.length - 1;
                const x = isLast ? Math.min(center, Math.max(geometry.left, width - PADDING.right - 20)) : center;
                return (
                  <text
                    key={bar.key}
                    x={x}
                    y={CHART_HEIGHT - 6}
                    textAnchor="middle"
                    fontSize={10.5}
                    fill="#6f7a8a"
                  >
                    {bar.label}
                  </text>
                );
              })}
            </svg>

            {hoveredBar ? (
              <div
                className="pointer-events-none absolute z-10 rounded-lg border border-white/10 bg-[#0d1016]/95 px-3 py-2 shadow-2xl shadow-black/40 backdrop-blur-sm"
                style={{ left: tooltipLeft, top: 6, width: TOOLTIP_WIDTH }}
              >
                <div className="text-[10.5px] font-medium tracking-wide text-muted">
                  {hoveredBar.sublabel}
                </div>
                <div className="mt-1.5 space-y-1">
                  <TooltipRow
                    colorClass="bg-down"
                    label="Download"
                    value={formatBytes(hoveredBar.internetRx)}
                  />
                  <TooltipRow
                    colorClass="bg-up"
                    label="Upload"
                    value={formatBytes(hoveredBar.internetTx)}
                  />
                </div>
                <div className="mt-1.5 flex items-center justify-between border-t border-white/[0.07] pt-1.5 text-[11px]">
                  <span className="text-muted">Total Internet</span>
                  <span className="font-medium text-ink tabular-nums">
                    {formatBytes(hoveredBar.totalInternet)}
                  </span>
                </div>
              </div>
            ) : null}
          </>
        ) : width > 0 && !loading ? (
          <div className="flex h-full items-center justify-center text-[13px] text-muted">
            No internet traffic recorded for this range.
          </div>
        ) : (
          <div className="flex h-full items-center justify-center text-[13px] text-muted">
            <span className="animate-pulse-soft">Loading history…</span>
          </div>
        )}
      </div>
    </section>
  );
}

import { useId, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useElementWidth } from "../hooks/useElementWidth";
import { formatClock, formatSpeed } from "../lib/format";
import {
  LIVE_WINDOW_SECONDS,
  buildLiveChart,
  liveTimeAtX,
  nearestPointIndex,
} from "../lib/series";
import type { SpeedPoint } from "../types";
import { LegendItem, TooltipRow } from "./chartBits";

const CHART_HEIGHT = 232;
const TOOLTIP_WIDTH = 156;

export function LiveChart({ points }: { points: SpeedPoint[] }) {
  const [containerRef, width] = useElementWidth<HTMLDivElement>();
  const [hoverX, setHoverX] = useState<number | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);
  const uid = useId().replace(/[^a-zA-Z0-9]/g, "");

  const chart = useMemo(() => buildLiveChart(points, width, CHART_HEIGHT), [points, width]);
  const latest = points.length > 0 ? points[points.length - 1]! : null;
  const visiblePoints = points.slice(-LIVE_WINDOW_SECONDS);

  const hoverIndex =
    hoverX !== null && chart.hasData
      ? nearestPointIndex(visiblePoints, liveTimeAtX(chart, hoverX))
      : -1;
  const hoverPoint = hoverIndex >= 0 ? (visiblePoints[hoverIndex] ?? null) : null;
  const hoverDown = hoverIndex >= 0 ? chart.down.points[hoverIndex] : undefined;
  const hoverUp = hoverIndex >= 0 ? chart.up.points[hoverIndex] : undefined;

  const lastDown = chart.down.points.length > 0 ? chart.down.points[chart.down.points.length - 1] : null;
  const lastUp = chart.up.points.length > 0 ? chart.up.points[chart.up.points.length - 1] : null;

  const handlePointerMove = (event: ReactPointerEvent<SVGSVGElement>) => {
    const svg = svgRef.current;
    if (!svg || !chart.hasData) return;
    const rect = svg.getBoundingClientRect();
    const x = event.clientX - rect.left;
    if (x < chart.left || x > chart.right) {
      setHoverX(null);
      return;
    }
    setHoverX(x);
  };

  let tooltipLeft = 8;
  if (hoverDown) {
    const gap = 14;
    let left = hoverDown.x + gap;
    if (left + TOOLTIP_WIDTH + 8 > width) left = hoverDown.x - TOOLTIP_WIDTH - gap;
    tooltipLeft = Math.max(8, left);
  }

  return (
    <section className="rounded-xl border border-hairline bg-card p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
        <div>
          <h2 className="text-[13px] font-medium text-slate-200">Throughput</h2>
          <p className="mt-0.5 text-xs text-muted">Internet traffic · last 60 seconds</p>
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
          <LegendItem
            colorClass="bg-down"
            label="Download"
            value={latest ? formatSpeed(latest.internet_rx_bps) : "—"}
          />
          <LegendItem
            colorClass="bg-up"
            label="Upload"
            value={latest ? formatSpeed(latest.internet_tx_bps) : "—"}
          />
        </div>
      </div>

      <div ref={containerRef} className="relative mt-3" style={{ height: CHART_HEIGHT }}>
        {width > 0 && chart.hasData ? (
          <>
            <svg
              ref={svgRef}
              width={width}
              height={CHART_HEIGHT}
              className="block select-none"
              role="img"
              aria-label="Live download and upload speed over the last 60 seconds"
              onPointerMove={handlePointerMove}
              onPointerLeave={() => setHoverX(null)}
            >
              <defs>
                <linearGradient id={`down-fill-${uid}`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="#38bdf8" stopOpacity="0.22" />
                  <stop offset="100%" stopColor="#38bdf8" stopOpacity="0" />
                </linearGradient>
                <linearGradient id={`up-fill-${uid}`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="#a78bfa" stopOpacity="0.18" />
                  <stop offset="100%" stopColor="#a78bfa" stopOpacity="0" />
                </linearGradient>
              </defs>

              {chart.yTicks.map((tick, index) => (
                <g key={index}>
                  <line
                    x1={chart.left}
                    x2={chart.right}
                    y1={tick.y}
                    y2={tick.y}
                    stroke={index === 0 ? "rgba(255,255,255,0.10)" : "rgba(255,255,255,0.05)"}
                    strokeDasharray={index === 0 ? undefined : "2 4"}
                  />
                  <text
                    x={chart.left - 10}
                    y={tick.y}
                    textAnchor="end"
                    dominantBaseline="middle"
                    fontSize={10.5}
                    fill="#8b95a5"
                    style={{ fontVariantNumeric: "tabular-nums" }}
                  >
                    {formatSpeed(tick.value)}
                  </text>
                </g>
              ))}

              {chart.xTicks.map((tick, index) => (
                <text
                  key={tick.label}
                  x={tick.x}
                  y={CHART_HEIGHT - 6}
                  textAnchor={
                    index === 0 ? "start" : index === chart.xTicks.length - 1 ? "end" : "middle"
                  }
                  fontSize={10.5}
                  fill="#6f7a8a"
                >
                  {tick.label}
                </text>
              ))}

              <path d={chart.up.areaPath} fill={`url(#up-fill-${uid})`} />
              <path d={chart.down.areaPath} fill={`url(#down-fill-${uid})`} />
              <path
                d={chart.up.linePath}
                fill="none"
                stroke="#a78bfa"
                strokeWidth={2}
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <path
                d={chart.down.linePath}
                fill="none"
                stroke="#38bdf8"
                strokeWidth={2}
                strokeLinecap="round"
                strokeLinejoin="round"
              />

              {lastDown ? (
                <circle cx={lastDown.x} cy={lastDown.y} r={3} fill="#38bdf8" stroke="#12151c" strokeWidth={1.5} />
              ) : null}
              {lastUp ? (
                <circle cx={lastUp.x} cy={lastUp.y} r={3} fill="#a78bfa" stroke="#12151c" strokeWidth={1.5} />
              ) : null}

              {hoverDown && hoverUp ? (
                <>
                  <line
                    x1={hoverDown.x}
                    x2={hoverDown.x}
                    y1={chart.top}
                    y2={chart.bottom}
                    stroke="rgba(255,255,255,0.22)"
                    strokeDasharray="3 3"
                  />
                  <circle
                    cx={hoverDown.x}
                    cy={hoverDown.y}
                    r={4}
                    fill="#38bdf8"
                    stroke="#12151c"
                    strokeWidth={2}
                  />
                  <circle cx={hoverUp.x} cy={hoverUp.y} r={4} fill="#a78bfa" stroke="#12151c" strokeWidth={2} />
                </>
              ) : null}
            </svg>

            {hoverPoint && hoverDown ? (
              <div
                className="pointer-events-none absolute z-10 rounded-lg border border-white/10 bg-[#0d1016]/95 px-3 py-2 shadow-2xl shadow-black/40 backdrop-blur-sm"
                style={{ left: tooltipLeft, top: 6, width: TOOLTIP_WIDTH }}
              >
                <div className="text-[10.5px] font-medium tracking-wide text-muted tabular-nums">
                  {formatClock(hoverPoint.ts, { seconds: true })}
                </div>
                <div className="mt-1.5 space-y-1">
                  <TooltipRow
                    colorClass="bg-down"
                    label="Download"
                    value={formatSpeed(hoverPoint.internet_rx_bps)}
                  />
                  <TooltipRow
                    colorClass="bg-up"
                    label="Upload"
                    value={formatSpeed(hoverPoint.internet_tx_bps)}
                  />
                </div>
              </div>
            ) : null}
          </>
        ) : width > 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-[13px] text-muted">
            <span className="inline-flex items-center gap-2">
              <span className="size-1.5 rounded-full bg-live animate-pulse-soft" aria-hidden="true" />
              Waiting for the first live sample…
            </span>
          </div>
        ) : null}
      </div>
    </section>
  );
}

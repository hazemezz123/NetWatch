import type { SpeedPoint } from "../types";
import { niceCeil } from "./scale";

/** The live chart always spans this many one-second samples. */
export const LIVE_WINDOW_SECONDS = 60;

export interface ChartPadding {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export const LIVE_PADDING: ChartPadding = { left: 64, right: 14, top: 14, bottom: 26 };

export interface ChartPoint {
  x: number;
  y: number;
  ts: number;
  value: number;
}

export interface SeriesGeometry {
  linePath: string;
  areaPath: string;
  points: ChartPoint[];
}

export interface YTick {
  y: number;
  value: number;
}

export interface XTick {
  x: number;
  label: string;
}

export interface LiveChartGeometry {
  width: number;
  height: number;
  left: number;
  right: number;
  top: number;
  bottom: number;
  startTs: number;
  endTs: number;
  yMax: number;
  yTicks: YTick[];
  xTicks: XTick[];
  down: SeriesGeometry;
  up: SeriesGeometry;
  hasData: boolean;
}

const TICK_DIVISIONS = 4;
const X_TICK_FRACTIONS = [0, 0.25, 0.5, 0.75, 1];
const X_TICK_LABELS = ["-60s", "-45s", "-30s", "-15s", "now"];
const ZERO_BASELINE_BPS = 1024;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function round2(value: number): number {
  return Math.round(value * 100) / 100;
}

const EMPTY_SERIES: SeriesGeometry = { linePath: "", areaPath: "", points: [] };

function smoothPath(points: ChartPoint[], top: number, bottom: number): string {
  if (points.length === 0) return "";
  const first = points[0]!;
  if (points.length === 1) return `M ${round2(first.x)} ${round2(first.y)}`;

  let path = `M ${round2(first.x)} ${round2(first.y)}`;
  for (let i = 0; i < points.length - 1; i += 1) {
    const p0 = points[i - 1] ?? points[i]!;
    const p1 = points[i]!;
    const p2 = points[i + 1]!;
    const p3 = points[i + 2] ?? p2;

    // Catmull-Rom control points converted to cubic Bezier segments.
    const c1x = p1.x + (p2.x - p0.x) / 6;
    const c1y = clamp(p1.y + (p2.y - p0.y) / 6, top, bottom);
    const c2x = p2.x - (p3.x - p1.x) / 6;
    const c2y = clamp(p2.y - (p3.y - p1.y) / 6, top, bottom);

    path += ` C ${round2(c1x)} ${round2(c1y)}, ${round2(c2x)} ${round2(c2y)}, ${round2(p2.x)} ${round2(p2.y)}`;
  }
  return path;
}

function buildSeries(
  points: SpeedPoint[],
  valueOf: (point: SpeedPoint) => number,
  xFor: (ts: number) => number,
  yFor: (value: number) => number,
  top: number,
  bottom: number,
): SeriesGeometry {
  if (points.length === 0) return EMPTY_SERIES;

  const chartPoints: ChartPoint[] = points.map((point) => {
    const value = Math.max(0, valueOf(point));
    return { x: xFor(point.ts), y: yFor(value), ts: point.ts, value };
  });

  const linePath = smoothPath(chartPoints, top, bottom);
  const first = chartPoints[0]!;
  const last = chartPoints[chartPoints.length - 1]!;
  const areaPath =
    chartPoints.length === 1
      ? `M ${round2(first.x)} ${round2(bottom)} L ${round2(first.x)} ${round2(first.y)} L ${round2(first.x)} ${round2(bottom)} Z`
      : `${linePath} L ${round2(last.x)} ${round2(bottom)} L ${round2(first.x)} ${round2(bottom)} Z`;

  return { linePath, areaPath, points: chartPoints };
}

/**
 * Compute everything the live SVG chart needs: smoothed paths, auto Y scale,
 * gridlines, and relative time ticks. Uses at most the latest 60 samples.
 */
export function buildLiveChart(points: SpeedPoint[], width: number, height: number): LiveChartGeometry {
  const safeWidth = Math.max(0, width);
  const safeHeight = Math.max(0, height);
  const left = Math.min(LIVE_PADDING.left, safeWidth * 0.5);
  const right = safeWidth - Math.min(LIVE_PADDING.right, safeWidth * 0.1);
  const top = Math.min(LIVE_PADDING.top, safeHeight * 0.2);
  const bottom = safeHeight - Math.min(LIVE_PADDING.bottom, safeHeight * 0.25);
  const plotWidth = Math.max(1, right - left);
  const plotHeight = Math.max(1, bottom - top);

  const visible = points.slice(-LIVE_WINDOW_SECONDS);
  if (visible.length === 0) {
    return {
      width: safeWidth,
      height: safeHeight,
      left,
      right,
      top,
      bottom,
      startTs: 0,
      endTs: 0,
      yMax: 0,
      yTicks: [],
      xTicks: [],
      down: EMPTY_SERIES,
      up: EMPTY_SERIES,
      hasData: false,
    };
  }

  const endTs = visible[visible.length - 1]!.ts;
  const startTs = endTs - (LIVE_WINDOW_SECONDS - 1);

  let maxValue = 0;
  for (const point of visible) {
    maxValue = Math.max(maxValue, point.internet_rx_bps, point.internet_tx_bps);
  }
  const yMax = niceCeil(maxValue) || ZERO_BASELINE_BPS;

  const xFor = (ts: number) =>
    left + clamp((ts - startTs) / (LIVE_WINDOW_SECONDS - 1), 0, 1) * plotWidth;
  const yFor = (value: number) => bottom - clamp(value / yMax, 0, 1) * plotHeight;

  const down = buildSeries(
    visible,
    (point) => point.internet_rx_bps,
    xFor,
    yFor,
    top,
    bottom,
  );
  const up = buildSeries(
    visible,
    (point) => point.internet_tx_bps,
    xFor,
    yFor,
    top,
    bottom,
  );

  const yTicks: YTick[] = [];
  for (let i = 0; i <= TICK_DIVISIONS; i += 1) {
    yTicks.push({
      y: bottom - (i / TICK_DIVISIONS) * plotHeight,
      value: (yMax * i) / TICK_DIVISIONS,
    });
  }

  const xTicks: XTick[] = X_TICK_FRACTIONS.map((fraction, index) => ({
    x: left + fraction * plotWidth,
    label: X_TICK_LABELS[index]!,
  }));

  return {
    width: safeWidth,
    height: safeHeight,
    left,
    right,
    top,
    bottom,
    startTs,
    endTs,
    yMax,
    yTicks,
    xTicks,
    down,
    up,
    hasData: true,
  };
}

/** Index of the sample nearest `targetTs`, or -1 when `points` is empty. */
export function nearestPointIndex(points: SpeedPoint[], targetTs: number): number {
  if (points.length === 0) return -1;
  let bestIndex = 0;
  let bestDistance = Math.abs(points[0]!.ts - targetTs);
  for (let i = 1; i < points.length; i += 1) {
    const distance = Math.abs(points[i]!.ts - targetTs);
    if (distance < bestDistance) {
      bestDistance = distance;
      bestIndex = i;
    }
  }
  return bestIndex;
}

/** Convert an SVG x coordinate into a timestamp on the visible 60s domain. */
export function liveTimeAtX(geometry: LiveChartGeometry, x: number): number {
  const span = geometry.right - geometry.left;
  if (span <= 0) return geometry.endTs;
  const fraction = clamp((x - geometry.left) / span, 0, 1);
  return geometry.startTs + fraction * (geometry.endTs - geometry.startTs);
}

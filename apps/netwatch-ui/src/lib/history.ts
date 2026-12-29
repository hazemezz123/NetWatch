import type { HistoryRange, TimelineBucket } from "../types";
import { formatDayHeading, formatDayLabel, formatHourLabel } from "./format";

/** One bar of the history chart: an hour bucket (Today) or a local day bucket. */
export interface HistoryBar {
  key: string;
  /** Short label for the X axis ("14:00", "Dec 29"). */
  label: string;
  /** Full heading for hover tooltips ("14:00 – 15:00", "Today", "Sun, Dec 20"). */
  sublabel: string;
  startTs: number;
  endTs: number;
  internetRx: number;
  internetTx: number;
  localRx: number;
  localTx: number;
  totalInternet: number;
}

function zeroBar(
  key: string,
  label: string,
  sublabel: string,
  startTs: number,
  endTs: number,
): HistoryBar {
  return {
    key,
    label,
    sublabel,
    startTs,
    endTs,
    internetRx: 0,
    internetTx: 0,
    localRx: 0,
    localTx: 0,
    totalInternet: 0,
  };
}

function addBucket(bar: HistoryBar, bucket: TimelineBucket): void {
  bar.internetRx += bucket.internet_rx;
  bar.internetTx += bucket.internet_tx;
  bar.localRx += bucket.local_rx;
  bar.localTx += bucket.local_tx;
  bar.totalInternet = bar.internetRx + bar.internetTx;
}

function toSeconds(date: Date): number {
  return Math.floor(date.getTime() / 1000);
}

function localDayStart(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

function addDays(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

function dayStartSeconds(date: Date): number {
  return toSeconds(localDayStart(date));
}

function buildToday(buckets: TimelineBucket[], now: Date): HistoryBar[] {
  const year = now.getFullYear();
  const month = now.getMonth();
  const day = now.getDate();
  const bars: HistoryBar[] = [];

  for (let hour = 0; hour < 24; hour += 1) {
    const start = new Date(year, month, day, hour, 0, 0, 0);
    const end = new Date(year, month, day, hour + 1, 0, 0, 0);
    const label = formatHourLabel(hour);
    const nextLabel = hour === 23 ? "00:00" : formatHourLabel(hour + 1);
    bars.push(
      zeroBar(`h-${toSeconds(start)}`, label, `${label} – ${nextLabel}`, toSeconds(start), toSeconds(end)),
    );
  }

  for (const bucket of buckets) {
    const date = new Date(bucket.bucket_ts * 1000);
    if (date.getFullYear() !== year || date.getMonth() !== month || date.getDate() !== day) {
      continue;
    }
    const bar = bars[date.getHours()];
    if (bar) addBucket(bar, bucket);
  }

  return bars;
}

function buildDaySlots(days: number, buckets: TimelineBucket[], now: Date): HistoryBar[] {
  const today = localDayStart(now);
  const first = addDays(today, -(days - 1));
  const bars: HistoryBar[] = [];
  const slotByDayStart = new Map<number, number>();

  for (let i = 0; i < days; i += 1) {
    const start = addDays(first, i);
    const end = addDays(first, i + 1);
    const startTs = toSeconds(start);
    const endTs = toSeconds(end);
    slotByDayStart.set(startTs, i);
    bars.push(
      zeroBar(`d-${startTs}`, formatDayLabel(startTs), formatDayHeading(startTs, now), startTs, endTs),
    );
  }

  for (const bucket of buckets) {
    const bucketDayStart = dayStartSeconds(new Date(bucket.bucket_ts * 1000));
    const index = slotByDayStart.get(bucketDayStart);
    if (index !== undefined) addBucket(bars[index]!, bucket);
  }

  return bars;
}

function buildAll(buckets: TimelineBucket[], now: Date): HistoryBar[] {
  if (buckets.length === 0) return [];

  const todayStartTs = toSeconds(localDayStart(now));
  let earliestDayTs = Number.POSITIVE_INFINITY;
  for (const bucket of buckets) {
    const candidate = dayStartSeconds(new Date(bucket.bucket_ts * 1000));
    if (candidate <= todayStartTs && candidate < earliestDayTs) {
      earliestDayTs = candidate;
    }
  }
  if (!Number.isFinite(earliestDayTs)) return [];

  // Count local calendar days from the earliest bucket day through today.
  let days = 1;
  let cursor = new Date(earliestDayTs * 1000);
  while (days < 20_000) {
    const next = addDays(cursor, 1);
    if (toSeconds(next) > todayStartTs) break;
    days += 1;
    cursor = next;
  }

  return buildDaySlots(days, buckets, now);
}

/**
 * Group hourly timeline buckets into chart bars: local hours for Today,
 * local days for 7d / 30d, and every day from the first recorded day through
 * today for All Time.
 */
export function groupTimeline(
  buckets: TimelineBucket[],
  range: HistoryRange,
  now: Date = new Date(),
): HistoryBar[] {
  switch (range) {
    case "today":
      return buildToday(buckets, now);
    case "7d":
      return buildDaySlots(7, buckets, now);
    case "30d":
      return buildDaySlots(30, buckets, now);
    case "all":
      return buildAll(buckets, now);
  }
}

/**
 * Pick evenly spaced bar indices to label on the X axis, always keeping the
 * first and last bars and never exceeding `maxLabels`.
 */
export function barLabelIndices(count: number, maxLabels: number): number[] {
  if (count <= 0) return [];
  if (count === 1) return [0];
  if (maxLabels <= 1) return [0];
  if (count <= maxLabels) return Array.from({ length: count }, (_, index) => index);

  const step = Math.ceil((count - 1) / (maxLabels - 1));
  const indices: number[] = [];
  for (let i = 0; i < count - 1; i += step) indices.push(i);
  const last = count - 1;
  if (indices[indices.length - 1] !== last) indices.push(last);
  return indices;
}

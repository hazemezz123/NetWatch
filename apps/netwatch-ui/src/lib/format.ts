export interface FormattedValue {
  value: string;
  unit: string;
}

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"] as const;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

function sanitizeMagnitude(value: number): number {
  return Number.isFinite(value) && value > 0 ? value : 0;
}

function formatScaled(input: number, withRateSuffix: boolean): FormattedValue {
  const value = sanitizeMagnitude(input);
  const suffix = (unit: string) => (withRateSuffix ? `${unit}/s` : unit);

  if (value < 1024) {
    return { value: String(Math.round(value)), unit: suffix("B") };
  }

  let scaled = value;
  let unitIndex = 0;
  while (scaled >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    scaled /= 1024;
    unitIndex += 1;
  }

  let decimals = scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2;
  let text = scaled.toFixed(decimals);
  // Rounding can push e.g. 1023.7 KB up to "1024 KB"; promote to the next unit instead.
  if (Number(text) >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    scaled /= 1024;
    unitIndex += 1;
    decimals = scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2;
    text = scaled.toFixed(decimals);
  }

  return { value: text, unit: suffix(BYTE_UNITS[unitIndex]!) };
}

/** Split a byte count into a tabular numeric part and its unit ("1.50", "MB"). */
export function formatBytesParts(bytes: number): FormattedValue {
  return formatScaled(bytes, false);
}

/** Split a bytes-per-second rate into a numeric part and unit ("1.50", "MB/s"). */
export function formatSpeedParts(bps: number): FormattedValue {
  return formatScaled(bps, true);
}

export function formatBytes(bytes: number): string {
  const parts = formatBytesParts(bytes);
  return `${parts.value} ${parts.unit}`;
}

export function formatSpeed(bps: number): string {
  const parts = formatSpeedParts(bps);
  return `${parts.value} ${parts.unit}`;
}

export function formatCount(value: number): string {
  const safe = Number.isFinite(value) ? value : 0;
  return Math.round(safe).toLocaleString("en-US");
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

/** Local 24-hour clock time, optionally including seconds. */
export function formatClock(tsSeconds: number, options?: { seconds?: boolean }): string {
  const date = new Date(tsSeconds * 1000);
  const base = `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
  return options?.seconds ? `${base}:${pad2(date.getSeconds())}` : base;
}

/** Hour-of-day label such as "00:00" or "14:00". */
export function formatHourLabel(hour: number): string {
  const normalized = ((Math.trunc(hour) % 24) + 24) % 24;
  return `${pad2(normalized)}:00`;
}

/** Short local date label such as "Dec 29". */
export function formatDayLabel(tsSeconds: number): string {
  const date = new Date(tsSeconds * 1000);
  return `${MONTHS[date.getMonth()]} ${date.getDate()}`;
}

function isSameLocalDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/** Heading for a day: "Today", "Yesterday", or e.g. "Sun, Dec 20". */
export function formatDayHeading(dayStartSeconds: number, now: Date = new Date()): string {
  const date = new Date(dayStartSeconds * 1000);
  if (isSameLocalDay(date, now)) return "Today";
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (isSameLocalDay(date, yesterday)) return "Yesterday";
  return `${WEEKDAYS[date.getDay()]}, ${MONTHS[date.getMonth()]} ${date.getDate()}`;
}

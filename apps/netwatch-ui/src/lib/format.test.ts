import { describe, expect, test } from "bun:test";
import {
  formatBytes,
  formatBytesParts,
  formatClock,
  formatCount,
  formatDayHeading,
  formatDayLabel,
  formatHourLabel,
  formatSpeed,
  formatSpeedParts,
} from "./format";

describe("formatBytes / formatBytesParts", () => {
  test("keeps byte values below 1 KiB as whole bytes", () => {
    expect(formatBytesParts(0)).toEqual({ value: "0", unit: "B" });
    expect(formatBytesParts(512)).toEqual({ value: "512", unit: "B" });
    expect(formatBytesParts(1023)).toEqual({ value: "1023", unit: "B" });
  });

  test("scales with 1024 and picks decimals by magnitude", () => {
    expect(formatBytesParts(1024)).toEqual({ value: "1.00", unit: "KB" });
    expect(formatBytesParts(1536)).toEqual({ value: "1.50", unit: "KB" });
    expect(formatBytesParts(10 * 1024 * 1024)).toEqual({ value: "10.0", unit: "MB" });
    expect(formatBytesParts(150 * 1024 * 1024)).toEqual({ value: "150", unit: "MB" });
    expect(formatBytesParts(1.5 * 1024 ** 3)).toEqual({ value: "1.50", unit: "GB" });
    expect(formatBytesParts(2 * 1024 ** 4)).toEqual({ value: "2.00", unit: "TB" });
  });

  test("treats negative and non-finite values as zero", () => {
    expect(formatBytesParts(-5)).toEqual({ value: "0", unit: "B" });
    expect(formatBytesParts(Number.NaN)).toEqual({ value: "0", unit: "B" });
    expect(formatBytesParts(Number.POSITIVE_INFINITY)).toEqual({ value: "0", unit: "B" });
  });

  test("formatBytes joins value and unit", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1536)).toBe("1.50 KB");
    expect(formatBytes(5 * 1024 ** 3)).toBe("5.00 GB");
  });
});

describe("formatSpeed / formatSpeedParts", () => {
  test("appends per-second units", () => {
    expect(formatSpeedParts(0)).toEqual({ value: "0", unit: "B/s" });
    expect(formatSpeedParts(1536)).toEqual({ value: "1.50", unit: "KB/s" });
    expect(formatSpeedParts(2.5 * 1024 * 1024)).toEqual({ value: "2.50", unit: "MB/s" });
    expect(formatSpeed(1536)).toBe("1.50 KB/s");
    expect(formatSpeed(0)).toBe("0 B/s");
  });

  test("treats junk input as zero", () => {
    expect(formatSpeedParts(-100)).toEqual({ value: "0", unit: "B/s" });
  });
});

describe("formatCount", () => {
  test("groups thousands", () => {
    expect(formatCount(0)).toBe("0");
    expect(formatCount(12345)).toBe("12,345");
  });
});

describe("time labels", () => {
  test("formatClock renders local 24h time with optional seconds", () => {
    const ts = new Date(2026, 11, 29, 9, 5, 7).getTime() / 1000;
    expect(formatClock(ts)).toBe("09:05");
    expect(formatClock(ts, { seconds: true })).toBe("09:05:07");
    expect(formatClock(new Date(2026, 11, 29, 23, 59, 0).getTime() / 1000)).toBe("23:59");
  });

  test("formatHourLabel pads hours", () => {
    expect(formatHourLabel(0)).toBe("00:00");
    expect(formatHourLabel(9)).toBe("09:00");
    expect(formatHourLabel(23)).toBe("23:00");
  });

  test("formatDayLabel renders short local month and day", () => {
    const ts = new Date(2026, 11, 29, 12, 0, 0).getTime() / 1000;
    expect(formatDayLabel(ts)).toBe("Dec 29");
    const ts2 = new Date(2026, 0, 3, 8, 0, 0).getTime() / 1000;
    expect(formatDayLabel(ts2)).toBe("Jan 3");
  });

  test("formatDayHeading prefers Today/Yesterday and otherwise weekday + date", () => {
    const now = new Date(2026, 11, 29, 15, 30, 0);
    const today = new Date(2026, 11, 29, 0, 0, 0).getTime() / 1000;
    const yesterday = new Date(2026, 11, 28, 0, 0, 0).getTime() / 1000;
    const earlier = new Date(2026, 11, 20, 0, 0, 0).getTime() / 1000;
    const future = new Date(2026, 11, 30, 0, 0, 0).getTime() / 1000;

    expect(formatDayHeading(today, now)).toBe("Today");
    expect(formatDayHeading(yesterday, now)).toBe("Yesterday");
    expect(formatDayHeading(earlier, now)).toBe("Sun, Dec 20");
    expect(formatDayHeading(future, now)).toBe("Wed, Dec 30");
  });
});

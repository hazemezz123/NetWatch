import { describe, expect, test } from "bun:test";
import type { TimelineBucket } from "../types";
import { barLabelIndices, groupTimeline } from "./history";

const NOW = new Date(2026, 11, 29, 15, 30, 0);

function localTs(year: number, monthIndex: number, day: number, hour = 0, minute = 0): number {
  return new Date(year, monthIndex, day, hour, minute, 0).getTime() / 1000;
}

function bucket(
  bucket_ts: number,
  rx: number,
  tx: number,
  lrx = 0,
  ltx = 0,
  vrx = 0,
  vtx = 0,
): TimelineBucket {
  return {
    bucket_ts,
    internet_rx: rx,
    internet_tx: tx,
    local_rx: lrx,
    local_tx: ltx,
    vpn_rx: vrx,
    vpn_tx: vtx,
  };
}

describe("groupTimeline for today", () => {
  test("builds 24 local-hour slots starting at midnight and sums buckets", () => {
    const buckets = [
      bucket(localTs(2026, 11, 29, 9), 1000, 100, 7, 3),
      bucket(localTs(2026, 11, 29, 14), 500, 0),
      bucket(localTs(2026, 11, 28, 14), 9999, 9999), // yesterday, ignored
    ];
    const bars = groupTimeline(buckets, "today", NOW);

    expect(bars).toHaveLength(24);
    expect(bars[0]!.startTs).toBe(localTs(2026, 11, 29, 0));
    expect(bars[0]!.totalInternet).toBe(0);
    expect(bars[0]!.label).toBe("00:00");
    expect(bars[0]!.sublabel).toBe("00:00 – 01:00");

    const nine = bars[9]!;
    expect(nine.label).toBe("09:00");
    expect(nine.sublabel).toBe("09:00 – 10:00");
    expect(nine.internetRx).toBe(1000);
    expect(nine.internetTx).toBe(100);
    expect(nine.localRx).toBe(7);
    expect(nine.localTx).toBe(3);
    expect(nine.totalInternet).toBe(1100);
    expect(nine.startTs).toBe(localTs(2026, 11, 29, 9));
    expect(nine.endTs).toBe(localTs(2026, 11, 29, 10));

    expect(bars[14]!.totalInternet).toBe(500);
    expect(bars[23]!.label).toBe("23:00");
    expect(bars[23]!.sublabel).toBe("23:00 – 00:00");

    const total = bars.reduce((sum, bar) => sum + bar.totalInternet, 0);
    expect(total).toBe(1600);
  });

  test("counts only direct Internet bytes and excludes VPN-tunneled buckets from chart bars", () => {
    const buckets = [
      bucket(localTs(2026, 11, 29, 9), 1000, 100, 7, 3, 50_000, 40_000),
    ];
    const bars = groupTimeline(buckets, "today", NOW);
    const nine = bars[9]!;
    expect(nine.internetRx).toBe(1000);
    expect(nine.internetTx).toBe(100);
    expect(nine.totalInternet).toBe(1100);
    expect(bars.reduce((sum, bar) => sum + bar.totalInternet, 0)).toBe(1100);
  });
});

describe("groupTimeline for day ranges", () => {
  test("7d produces 7 local-day slots ending today with friendly sublabels", () => {
    const buckets = [
      bucket(localTs(2026, 11, 23, 10), 10, 1),
      bucket(localTs(2026, 11, 25, 5), 20, 2),
      bucket(localTs(2026, 11, 29, 10), 30, 3),
      bucket(localTs(2026, 11, 22, 23), 999, 999), // 8 days ago, ignored
    ];
    const bars = groupTimeline(buckets, "7d", NOW);

    expect(bars).toHaveLength(7);
    expect(bars[0]!.startTs).toBe(localTs(2026, 11, 23));
    expect(bars[0]!.label).toBe("Dec 23");
    expect(bars[0]!.sublabel).toBe("Wed, Dec 23");
    expect(bars[0]!.totalInternet).toBe(11);

    expect(bars[2]!.internetRx).toBe(20);
    expect(bars[2]!.internetTx).toBe(2);

    // Dec 28 is yesterday, Dec 29 is today.
    expect(bars[5]!.label).toBe("Dec 28");
    expect(bars[5]!.sublabel).toBe("Yesterday");
    expect(bars[6]!.label).toBe("Dec 29");
    expect(bars[6]!.sublabel).toBe("Today");
    expect(bars[6]!.totalInternet).toBe(33);
    expect(bars[6]!.endTs).toBe(localTs(2026, 11, 30));

    const total = bars.reduce((sum, bar) => sum + bar.totalInternet, 0);
    expect(total).toBe(66);
  });

  test("30d produces 30 local-day slots starting Nov 30", () => {
    const buckets = [
      bucket(localTs(2026, 10, 29, 23), 999, 0), // too old
      bucket(localTs(2026, 10, 30, 5), 5, 5),
      bucket(localTs(2026, 11, 29, 1), 30, 0),
    ];
    const bars = groupTimeline(buckets, "30d", NOW);

    expect(bars).toHaveLength(30);
    expect(bars[0]!.startTs).toBe(localTs(2026, 10, 30));
    expect(bars[0]!.label).toBe("Nov 30");
    expect(bars[0]!.totalInternet).toBe(10);
    expect(bars[29]!.label).toBe("Dec 29");
    expect(bars[29]!.sublabel).toBe("Today");
    expect(bars[29]!.totalInternet).toBe(30);
  });

  test("all spans from the earliest bucket day through today (up to 40 bars)", () => {
    const buckets = [
      bucket(localTs(2026, 10, 20, 12), 1, 2), // Nov 20
      bucket(localTs(2026, 10, 20, 13), 3, 4),
      bucket(localTs(2026, 11, 29, 12), 5, 6), // Dec 29
      bucket(localTs(2027, 0, 1, 0), 999, 999), // future, ignored
    ];
    const bars = groupTimeline(buckets, "all", NOW);

    expect(bars).toHaveLength(40);
    expect(bars[0]!.label).toBe("Nov 20");
    expect(bars[0]!.totalInternet).toBe(10);
    expect(bars[39]!.label).toBe("Dec 29");
    expect(bars[39]!.sublabel).toBe("Today");
    expect(bars[39]!.totalInternet).toBe(11);
    expect(bars.every((bar, i) => i === 0 || bar.startTs > bars[i - 1]!.startTs)).toBe(true);
  });

  test("all returns an empty array when there are no buckets", () => {
    expect(groupTimeline([], "all", NOW)).toEqual([]);
  });

  test("empty day ranges still produce zeroed slots", () => {
    const bars = groupTimeline([], "7d", NOW);
    expect(bars).toHaveLength(7);
    expect(bars.every((bar) => bar.totalInternet === 0)).toBe(true);
    expect(groupTimeline([], "today", NOW)).toHaveLength(24);
  });
});

describe("barLabelIndices", () => {
  test("returns all indices when they fit", () => {
    expect(barLabelIndices(0, 6)).toEqual([]);
    expect(barLabelIndices(1, 6)).toEqual([0]);
    expect(barLabelIndices(7, 7)).toEqual([0, 1, 2, 3, 4, 5, 6]);
  });

  test("thins out labels evenly and always keeps the first and last", () => {
    expect(barLabelIndices(24, 6)).toEqual([0, 5, 10, 15, 20, 23]);
    expect(barLabelIndices(30, 8)).toEqual([0, 5, 10, 15, 20, 25, 29]);
    expect(barLabelIndices(3, 2)).toEqual([0, 2]);

    const many = barLabelIndices(40, 6);
    expect(many[0]).toBe(0);
    expect(many[many.length - 1]).toBe(39);
    expect(many.length).toBeLessThanOrEqual(6);
    expect(new Set(many).size).toBe(many.length);
  });
});

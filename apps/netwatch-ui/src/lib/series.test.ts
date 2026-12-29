import { describe, expect, test } from "bun:test";
import type { SpeedPoint } from "../types";
import {
  LIVE_WINDOW_SECONDS,
  buildLiveChart,
  liveTimeAtX,
  nearestPointIndex,
} from "./series";

function point(ts: number, rx: number, tx: number): SpeedPoint {
  return {
    ts,
    internet_rx_bps: rx,
    internet_tx_bps: tx,
    local_rx_bps: 0,
    local_tx_bps: 0,
  };
}

describe("buildLiveChart", () => {
  test("returns an empty model for no points", () => {
    const chart = buildLiveChart([], 800, 240);
    expect(chart.hasData).toBe(false);
    expect(chart.down.points).toEqual([]);
    expect(chart.up.points).toEqual([]);
    expect(chart.down.linePath).toBe("");
    expect(chart.down.areaPath).toBe("");
    expect(chart.up.linePath).toBe("");
    expect(chart.up.areaPath).toBe("");
  });

  test("builds dual series with auto Y scale and a 60s window", () => {
    const points = [point(100, 1000, 500), point(101, 2000, 500), point(102, 3000, 500)];
    const chart = buildLiveChart(points, 800, 240);

    expect(LIVE_WINDOW_SECONDS).toBe(60);
    expect(chart.hasData).toBe(true);
    // niceCeil(3000) = 5000
    expect(chart.yMax).toBe(5000);

    expect(chart.down.points).toHaveLength(3);
    expect(chart.up.points).toHaveLength(3);

    // Plot bounds.
    expect(chart.right).toBeLessThan(800);
    expect(chart.bottom).toBeLessThan(240);
    for (const p of [...chart.down.points, ...chart.up.points]) {
      expect(p.x).toBeGreaterThanOrEqual(chart.left);
      expect(p.x).toBeLessThanOrEqual(chart.right + 1e-6);
      expect(p.y).toBeGreaterThanOrEqual(chart.top - 1e-6);
      expect(p.y).toBeLessThanOrEqual(chart.bottom + 1e-6);
    }

    // Last sample sits on the right edge; X increases monotonically.
    expect(chart.down.points[2]!.x).toBeCloseTo(chart.right, 5);
    expect(chart.down.points[1]!.x).toBeGreaterThan(chart.down.points[0]!.x);
    // Y for 3000 / 5000 of plot height.
    const expectedY = chart.bottom - (3000 / 5000) * (chart.bottom - chart.top);
    expect(chart.down.points[2]!.y).toBeCloseTo(expectedY, 5);
    // Upload is constant at 500.
    const expectedUpY = chart.bottom - (500 / 5000) * (chart.bottom - chart.top);
    expect(chart.up.points[1]!.y).toBeCloseTo(expectedUpY, 5);
  });

  test("keeps only the latest 60 samples and anchors the first at the left edge", () => {
    const points: SpeedPoint[] = [];
    for (let i = 0; i < 70; i++) points.push(point(1000 + i, 100 + i, 10));
    const chart = buildLiveChart(points, 800, 240);

    expect(chart.down.points).toHaveLength(60);
    expect(chart.down.points[0]!.ts).toBe(1010);
    expect(chart.down.points[0]!.x).toBeCloseTo(chart.left, 5);
    expect(chart.down.points[59]!.ts).toBe(1069);
    expect(chart.down.points[59]!.x).toBeCloseTo(chart.right, 5);
  });

  test("uses a 1 KB/s baseline when every sample is zero", () => {
    const chart = buildLiveChart([point(1, 0, 0), point(2, 0, 0)], 600, 200);
    expect(chart.hasData).toBe(true);
    expect(chart.yMax).toBe(1024);
    expect(chart.down.points[1]!.y).toBeCloseTo(chart.bottom, 5);
  });

  test("draws smooth cubic curves and closed area fills", () => {
    const chart = buildLiveChart([point(1, 10, 5), point(2, 30, 25), point(3, 20, 10)], 800, 240);
    expect(chart.down.linePath.startsWith("M ")).toBe(true);
    expect(chart.down.linePath).toContain(" C ");
    expect(chart.down.areaPath.startsWith("M ")).toBe(true);
    expect(chart.down.areaPath.endsWith(" Z")).toBe(true);
    expect(chart.up.linePath).toContain(" C ");
    expect(chart.up.areaPath.endsWith(" Z")).toBe(true);
    expect(chart.down.areaPath).toContain(`L ${chart.down.points[2]!.x} ${chart.bottom}`);
  });

  test("handles a single sample without curve commands", () => {
    const chart = buildLiveChart([point(1, 500, 250)], 600, 200);
    expect(chart.down.points).toHaveLength(1);
    expect(chart.down.linePath.startsWith("M ")).toBe(true);
    expect(chart.down.linePath).not.toContain(" C ");
    expect(chart.down.areaPath.endsWith(" Z")).toBe(true);
  });

  test("emits five evenly spaced Y ticks and five relative X ticks", () => {
    const chart = buildLiveChart([point(10, 400, 0), point(11, 800, 0)], 800, 240);
    // niceCeil(800) = 1000, split into four even divisions.
    expect(chart.yTicks).toHaveLength(5);
    expect(chart.yTicks.map((t) => t.value)).toEqual([0, 250, 500, 750, 1000]);
    expect(chart.yTicks[0]!.y).toBeCloseTo(chart.bottom, 5);
    expect(chart.yTicks[4]!.y).toBeCloseTo(chart.top, 5);
    expect(chart.xTicks.map((t) => t.label)).toEqual(["-60s", "-45s", "-30s", "-15s", "now"]);
    expect(chart.xTicks[0]!.x).toBeCloseTo(chart.left, 5);
    expect(chart.xTicks[4]!.x).toBeCloseTo(chart.right, 5);
  });
});

describe("hover helpers", () => {
  const points = [point(100, 1, 0), point(101, 2, 0), point(102, 3, 0)];

  test("nearestPointIndex finds the closest sample and clamps at the edges", () => {
    expect(nearestPointIndex([], 100)).toBe(-1);
    expect(nearestPointIndex(points, 100)).toBe(0);
    expect(nearestPointIndex(points, 101)).toBe(1);
    expect(nearestPointIndex(points, 100.4)).toBe(0);
    expect(nearestPointIndex(points, 100.6)).toBe(1);
    expect(nearestPointIndex(points, 50)).toBe(0);
    expect(nearestPointIndex(points, 999)).toBe(2);
  });

  test("liveTimeAtX maps pixel positions onto the visible time domain", () => {
    const chart = buildLiveChart(points, 800, 240);
    expect(liveTimeAtX(chart, chart.left)).toBeCloseTo(102 - 59, 5);
    expect(liveTimeAtX(chart, chart.right)).toBeCloseTo(102, 5);
    const midTs = liveTimeAtX(chart, (chart.left + chart.right) / 2);
    expect(midTs).toBeCloseTo(102 - 59 / 2, 5);
  });
});

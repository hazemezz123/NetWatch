import { describe, expect, test } from "bun:test";
import { niceCeil } from "./scale";

describe("niceCeil", () => {
  test("returns zero for zero, negative, and non-finite values", () => {
    expect(niceCeil(0)).toBe(0);
    expect(niceCeil(-12)).toBe(0);
    expect(niceCeil(Number.NaN)).toBe(0);
    expect(niceCeil(Number.POSITIVE_INFINITY)).toBe(0);
  });

  test("rounds up to the next 1 / 2 / 2.5 / 5 × 10^n step", () => {
    expect(niceCeil(0.8)).toBe(1);
    expect(niceCeil(1)).toBe(1);
    expect(niceCeil(1.2)).toBe(2);
    expect(niceCeil(2)).toBe(2);
    expect(niceCeil(2.1)).toBe(2.5);
    expect(niceCeil(2.5)).toBe(2.5);
    expect(niceCeil(3)).toBe(5);
    expect(niceCeil(5)).toBe(5);
    expect(niceCeil(5.1)).toBe(10);
    expect(niceCeil(7)).toBe(10);
    expect(niceCeil(10)).toBe(10);
  });

  test("handles fractional and large magnitudes", () => {
    expect(niceCeil(0.03)).toBe(0.05);
    expect(niceCeil(0.3)).toBe(0.5);
    expect(niceCeil(1536)).toBe(2000);
    expect(niceCeil(123_456)).toBe(200_000);
  });
});

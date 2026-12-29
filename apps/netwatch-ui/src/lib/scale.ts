/**
 * Round a positive magnitude up to a readable axis maximum using the
 * 1 / 2 / 2.5 / 5 × 10^n ladder. Returns 0 for zero, negative, or non-finite
 * values so callers can choose their own baseline.
 */
export function niceCeil(value: number): number {
  if (!Number.isFinite(value) || value <= 0) return 0;

  const exponent = Math.floor(Math.log10(value));
  const base = 10 ** exponent;
  const fraction = value / base;

  let nice: number;
  if (fraction <= 1) nice = 1;
  else if (fraction <= 2) nice = 2;
  else if (fraction <= 2.5) nice = 2.5;
  else if (fraction <= 5) nice = 5;
  else nice = 10;

  // Trim floating-point noise such as 0.30000000000000004.
  return Number((nice * base).toPrecision(12));
}

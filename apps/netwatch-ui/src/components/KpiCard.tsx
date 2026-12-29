import type { ReactNode } from "react";

export type KpiAccent = "down" | "up" | "live" | "warn" | "neutral";

const ACCENT_CLASS: Record<KpiAccent, string> = {
  down: "bg-down",
  up: "bg-up",
  live: "bg-live",
  warn: "bg-warn",
  neutral: "bg-white/25",
};

export function KpiCard({
  label,
  accent = "neutral",
  value,
  sub,
}: {
  label: string;
  accent?: KpiAccent;
  value: ReactNode;
  sub?: ReactNode;
}) {
  return (
    <section className="rounded-xl border border-hairline bg-card p-5">
      <div className="flex items-center gap-2">
        <span className={`size-1.5 rounded-full ${ACCENT_CLASS[accent]}`} aria-hidden="true" />
        <h2 className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted">{label}</h2>
      </div>
      <div className="mt-3.5 flex items-baseline gap-1.5">{value}</div>
      {sub ? (
        <div className="mt-3 flex min-h-[18px] flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          {sub}
        </div>
      ) : null}
    </section>
  );
}

export function KpiValue({ value, unit }: { value: string; unit: string }) {
  return (
    <>
      <span className="text-[30px] font-semibold leading-none tracking-[-0.02em] text-ink tabular-nums">
        {value}
      </span>
      <span className="text-[13px] font-medium text-muted">{unit}</span>
    </>
  );
}

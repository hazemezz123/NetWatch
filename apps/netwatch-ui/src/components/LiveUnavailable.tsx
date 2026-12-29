import { ShieldIcon } from "./icons";

export function LiveUnavailable({
  reason,
  onViewHistory,
}: {
  reason: string | null;
  onViewHistory: () => void;
}) {
  return (
    <section className="flex flex-col items-center rounded-xl border border-hairline bg-card px-6 py-16 text-center">
      <div className="flex size-10 items-center justify-center rounded-full border border-warn/25 bg-warn/10 text-warn">
        <ShieldIcon className="size-4.5" />
      </div>
      <h2 className="mt-4 text-[15px] font-medium text-ink">Live capture is unavailable</h2>
      <p className="mt-2 max-w-md text-[13px] leading-6 text-muted">
        {reason ??
          "NetWatch could not start the live ETW session. Historical usage is still available."}
      </p>
      <button
        type="button"
        onClick={onViewHistory}
        className="mt-5 inline-flex h-8 items-center rounded-lg border border-hairline bg-white/[0.04] px-3.5 text-xs font-medium text-slate-200 transition-colors hover:bg-white/[0.07] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
      >
        View history
      </button>
    </section>
  );
}

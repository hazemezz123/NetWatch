import type { AppStatus, ViewTab } from "../types";
import { BarsIcon, NetWatchMark, PulseIcon, SettingsIcon } from "./icons";

const TABS: { id: ViewTab; label: string; icon: typeof PulseIcon }[] = [
  { id: "live", label: "Live", icon: PulseIcon },
  { id: "history", label: "History", icon: BarsIcon },
];

function StatusPill({ live, detail }: { live: boolean; detail: string | null }) {
  return (
    <span
      title={detail ?? (live ? "Live capture is running" : "Showing recorded history")}
      className={`inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full border px-2.5 text-[11px] font-medium tracking-wide ${
        live
          ? "border-live/25 bg-live/[0.08] text-emerald-300"
          : "border-warn/25 bg-warn/[0.08] text-amber-300"
      }`}
    >
      <span
        className={`size-1.5 rounded-full ${live ? "bg-live animate-pulse-soft" : "bg-warn"}`}
        aria-hidden="true"
      />
      {live ? "Live" : "History Only"}
    </span>
  );
}

function VpnPill({ adapters }: { adapters: string[] }) {
  const names = adapters.join(", ");
  const adapterLabel = adapters.length === 1 ? "VPN adapter" : "VPN adapters";
  const tooltip =
    `VPN active — ${adapterLabel}: ${names}. ` +
    "VPN-tunneled traffic is tracked separately per app so encapsulated packets are not counted twice; " +
    "top-level totals, KPIs, charts, and the tray tooltip show direct Internet traffic only.";
  return (
    <span
      title={tooltip}
      aria-label={`VPN active: ${names}`}
      className="inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full border border-sky-400/25 bg-sky-400/[0.08] px-2.5 text-[11px] font-medium tracking-wide text-sky-300"
    >
      <span className="size-1.5 rounded-full bg-sky-400" aria-hidden="true" />
      VPN
    </span>
  );
}

function UpdatePill({ version, onClick }: { version: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={`NetWatch v${version} is available — open Settings to install`}
      className="inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full border border-sky-400/20 bg-sky-400/[0.06] px-2.5 text-[11px] font-medium tracking-wide text-sky-200/90 transition-colors hover:border-sky-400/35 hover:bg-sky-400/[0.12] focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
    >
      <span className="size-1.5 rounded-full bg-sky-400" aria-hidden="true" />
      Update v{version}
    </button>
  );
}

export function Header({
  status,
  tab,
  updateVersion,
  onOpenUpdates,
  onTabChange,
  onOpenSettings,
}: {
  status: AppStatus | null;
  tab: ViewTab;
  updateVersion: string | null;
  onOpenUpdates: () => void;
  onTabChange: (tab: ViewTab) => void;
  onOpenSettings: () => void;
}) {
  return (
    <header className="relative z-30 shrink-0 border-b border-hairline bg-canvas/90 backdrop-blur-md">
      <div className="mx-auto flex h-14 w-full max-w-[1180px] items-center gap-3 px-5 sm:px-8">
        <div className="flex items-center gap-2.5">
          <NetWatchMark className="size-6" />
          <span className="text-[15px] font-semibold tracking-[-0.01em] text-ink">NetWatch</span>
        </div>

        {status ? <StatusPill live={status.is_live} detail={status.live_error} /> : null}
        {status && (status.vpn_active || status.vpn_adapters.length > 0) ? (
          <VpnPill adapters={status.vpn_adapters} />
        ) : null}
        {updateVersion ? <UpdatePill version={updateVersion} onClick={onOpenUpdates} /> : null}

        <div
          role="tablist"
          aria-label="Views"
          className="ml-auto inline-flex items-center rounded-lg border border-hairline bg-white/[0.03] p-0.5"
        >
          {TABS.map((entry) => {
            const Icon = entry.icon;
            const active = tab === entry.id;
            return (
              <button
                key={entry.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => onTabChange(entry.id)}
                className={`inline-flex h-7 items-center gap-1.5 rounded-[7px] px-3 text-[12.5px] font-medium transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40 ${
                  active
                    ? "bg-white/[0.09] text-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.05)]"
                    : "text-muted hover:text-slate-200"
                }`}
              >
                <Icon className={`size-3.5 ${active ? "opacity-80" : "opacity-60"}`} />
                {entry.label}
              </button>
            );
          })}
        </div>

        <button
          type="button"
          onClick={onOpenSettings}
          aria-label="Settings"
          title="Settings"
          className="-mr-1.5 inline-flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-white/[0.05] hover:text-slate-200 focus:outline-none focus-visible:ring-2 focus-visible:ring-sky-400/40"
        >
          <SettingsIcon className="size-[15px]" />
        </button>
      </div>
    </header>
  );
}

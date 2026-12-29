import { formatBytes, formatBytesParts, formatCount, formatSpeed, formatSpeedParts } from "../lib/format";
import { topConsumer, totalInternet, totalLocal, type AppRow } from "../lib/rows";
import type { SpeedPoint } from "../types";
import { KpiCard, KpiValue } from "./KpiCard";

export function LiveKpis({ rows, points }: { rows: AppRow[]; points: SpeedPoint[] }) {
  const latest = points.length > 0 ? points[points.length - 1]! : null;
  let peakRx = 0;
  let peakTx = 0;
  for (const point of points) {
    peakRx = Math.max(peakRx, point.internet_rx_bps);
    peakTx = Math.max(peakTx, point.internet_tx_bps);
  }

  let sessionInternet = 0;
  let sessionLocal = 0;
  for (const row of rows) {
    sessionInternet += totalInternet(row);
    sessionLocal += totalLocal(row);
  }

  const down = formatSpeedParts(latest?.internet_rx_bps ?? 0);
  const up = formatSpeedParts(latest?.internet_tx_bps ?? 0);
  const session = formatBytesParts(sessionInternet);

  return (
    <div className="grid grid-cols-1 gap-3 sm:grid-cols-3 sm:gap-4">
      <KpiCard
        label="Download Speed"
        accent="down"
        value={<KpiValue value={down.value} unit={down.unit} />}
        sub={
          <>
            Peak <span className="text-slate-300 tabular-nums">{formatSpeed(peakRx)}</span> in the last
            60s
          </>
        }
      />
      <KpiCard
        label="Upload Speed"
        accent="up"
        value={<KpiValue value={up.value} unit={up.unit} />}
        sub={
          <>
            Peak <span className="text-slate-300 tabular-nums">{formatSpeed(peakTx)}</span> in the last
            60s
          </>
        }
      />
      <KpiCard
        label="Session Internet"
        accent="neutral"
        value={<KpiValue value={session.value} unit={session.unit} />}
        sub={
          <>
            Local traffic{" "}
            <span className="text-slate-300 tabular-nums">{formatBytes(sessionLocal)}</span>
          </>
        }
      />
    </div>
  );
}

export function HistoryKpis({ rows, loading }: { rows: AppRow[]; loading: boolean }) {
  let rx = 0;
  let tx = 0;
  let local = 0;
  for (const row of rows) {
    rx += row.internetRx;
    tx += row.internetTx;
    local += totalLocal(row);
  }
  const top = topConsumer(rows);
  const total = formatBytesParts(rx + tx);
  const localParts = formatBytesParts(local);

  return (
    <div
      className={`grid grid-cols-1 gap-3 transition-opacity duration-200 sm:grid-cols-3 sm:gap-4 ${
        loading ? "opacity-60" : ""
      }`}
    >
      <KpiCard
        label="Total Internet"
        accent="neutral"
        value={<KpiValue value={total.value} unit={total.unit} />}
        sub={
          <>
            <span className="inline-flex items-center gap-1.5">
              <span className="size-1.5 rounded-full bg-down" aria-hidden="true" />
              Down <span className="text-slate-300 tabular-nums">{formatBytes(rx)}</span>
            </span>
            <span className="text-white/15" aria-hidden="true">
              ·
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="size-1.5 rounded-full bg-up" aria-hidden="true" />
              Up <span className="text-slate-300 tabular-nums">{formatBytes(tx)}</span>
            </span>
          </>
        }
      />
      <KpiCard
        label="Active Apps"
        accent="live"
        value={
          <span className="text-[30px] font-semibold leading-none tracking-[-0.02em] text-ink tabular-nums">
            {formatCount(rows.length)}
          </span>
        }
        sub={
          top ? (
            <>
              Top consumer{" "}
              <span className="max-w-[190px] truncate text-slate-300" title={top.name}>
                {top.name}
              </span>
            </>
          ) : (
            "No internet activity"
          )
        }
      />
      <KpiCard
        label="Local Traffic"
        accent="neutral"
        value={<KpiValue value={localParts.value} unit={localParts.unit} />}
        sub="Private and loopback traffic"
      />
    </div>
  );
}

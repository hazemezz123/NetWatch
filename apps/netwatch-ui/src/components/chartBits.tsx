export function TooltipRow({
  colorClass,
  label,
  value,
}: {
  colorClass: string;
  label: string;
  value: string;
}) {
  return (
    <div className="flex items-center gap-1.5 text-[11px]">
      <span className={`size-1.5 shrink-0 rounded-full ${colorClass}`} aria-hidden="true" />
      <span className="text-muted">{label}</span>
      <span className="ml-auto pl-4 font-medium text-slate-100 tabular-nums">{value}</span>
    </div>
  );
}

export function LegendItem({
  colorClass,
  label,
  value,
}: {
  colorClass: string;
  label: string;
  value: string;
}) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <span className={`h-[2px] w-3 rounded-full ${colorClass}`} aria-hidden="true" />
      <span className="text-muted">{label}</span>
      <span className="font-medium text-slate-200 tabular-nums">{value}</span>
    </span>
  );
}

const MONOGRAM_STYLES = [
  "bg-sky-400/10 text-sky-200",
  "bg-violet-400/10 text-violet-200",
  "bg-emerald-400/10 text-emerald-200",
  "bg-amber-400/10 text-amber-200",
  "bg-rose-400/10 text-rose-200",
  "bg-cyan-400/10 text-cyan-200",
];

function hashName(name: string): number {
  let hash = 0;
  for (let i = 0; i < name.length; i += 1) {
    hash = (hash * 31 + name.charCodeAt(i)) | 0;
  }
  return Math.abs(hash);
}

export function monogramFor(name: string): string {
  const cleaned = name.replace(/\.(exe|com|app|bin)$/i, "").trim();
  const match = cleaned.match(/[a-z0-9]/i);
  return (match ? match[0] : "?").toUpperCase();
}

/** Native app icon when available, otherwise a calm tinted monogram tile. */
export function AppIcon({ name, dataUri }: { name: string; dataUri: string | null }) {
  if (dataUri) {
    return (
      <img
        src={dataUri}
        alt=""
        draggable={false}
        className="size-6 shrink-0 rounded-md object-contain"
      />
    );
  }

  const style = MONOGRAM_STYLES[hashName(name) % MONOGRAM_STYLES.length]!;
  return (
    <span
      aria-hidden="true"
      className={`inline-flex size-6 shrink-0 items-center justify-center rounded-md border border-white/[0.06] text-[10.5px] font-semibold ${style}`}
    >
      {monogramFor(name)}
    </span>
  );
}

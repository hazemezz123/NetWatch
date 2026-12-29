import { CloseIcon, ShieldIcon, SpinnerIcon } from "./icons";

export function AdminNotice({
  message,
  onDismiss,
  onRestartAsAdmin,
  restarting,
  restartMessage,
}: {
  message: string;
  onDismiss: () => void;
  onRestartAsAdmin: () => void;
  restarting: boolean;
  restartMessage: string | null;
}) {
  return (
    <div role="status" className="shrink-0 border-b border-warn/20 bg-warn/[0.07]">
      <div className="mx-auto flex w-full max-w-[1180px] flex-wrap items-center gap-x-3 gap-y-2 px-5 py-2 sm:px-8">
        <div className="flex min-w-0 flex-1 basis-[280px] items-start gap-2.5 sm:items-center">
          <ShieldIcon className="mt-0.5 size-3.5 shrink-0 text-warn sm:mt-0" />
          <div className="min-w-0">
            <p className="text-[12.5px] leading-5 text-amber-100/90">{message}</p>
            {restartMessage ? (
              <p className="text-[11.5px] leading-4 text-amber-200/75">{restartMessage}</p>
            ) : null}
          </div>
        </div>

        <button
          type="button"
          onClick={onRestartAsAdmin}
          disabled={restarting}
          className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-lg border border-warn/35 bg-warn/[0.14] px-2.5 text-[11.5px] font-medium text-amber-50 shadow-[inset_0_1px_0_rgba(255,255,255,0.06)] transition-colors hover:bg-warn/[0.24] focus:outline-none focus-visible:ring-2 focus-visible:ring-warn/50 disabled:cursor-default disabled:opacity-70"
        >
          {restarting ? (
            <SpinnerIcon className="size-3.5 animate-spin" />
          ) : (
            <ShieldIcon className="size-3.5 opacity-80" />
          )}
          {restarting ? "Waiting for UAC…" : "Restart as Administrator"}
        </button>

        <button
          type="button"
          onClick={onDismiss}
          aria-label="Dismiss notice"
          className="-mr-1 inline-flex size-6 shrink-0 items-center justify-center rounded-md text-amber-100/60 transition-colors hover:bg-warn/15 hover:text-amber-50 focus:outline-none focus-visible:ring-2 focus-visible:ring-warn/50"
        >
          <CloseIcon className="size-3.5" />
        </button>
      </div>
    </div>
  );
}

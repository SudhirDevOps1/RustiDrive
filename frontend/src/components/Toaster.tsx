import { useEffect, useRef } from "react";
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import { toastStore, useToastState, type ToastItem, type ToastKind } from "../hooks/useToast";
import { cn } from "../lib/utils";

const ICONS: Record<ToastKind, typeof Info> = { info: Info, success: CheckCircle2, warning: AlertTriangle, error: XCircle };
const COLORS: Record<ToastKind, string> = {
  info: "text-accent",
  success: "text-success",
  warning: "text-warning",
  error: "text-danger",
};

function ToastView({ item }: { item: ToastItem }) {
  const timer = useRef<number | null>(null);
  const arm = () => {
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => toastStore.dismiss(item.id), item.ttl);
  };
  useEffect(() => {
    arm();
    return () => {
      if (timer.current) window.clearTimeout(timer.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [item.id]);

  const Icon = ICONS[item.kind];
  return (
    <div
      role="status"
      onMouseEnter={() => timer.current && window.clearTimeout(timer.current)}
      onMouseLeave={arm}
      className="pointer-events-auto flex w-full animate-rise items-start gap-3 rounded-xl border border-border bg-panel p-3 shadow-pop"
    >
      <Icon size={18} className={cn("mt-0.5 shrink-0", COLORS[item.kind])} />
      <div className="min-w-0 flex-1">
        <div className="text-sm font-semibold">{item.title}</div>
        {item.message && <div className="mt-0.5 break-words text-xs leading-relaxed text-muted">{item.message}</div>}
        {item.action && (
          <button
            type="button"
            onClick={() => {
              toastStore.dismiss(item.id);
              item.action?.run();
            }}
            className="mt-2 rounded-md border border-accent-b/40 px-2 py-0.5 text-xs font-medium text-accent transition hover:bg-accent/10"
          >
            {item.action.label}
          </button>
        )}
      </div>
      <button type="button" onClick={() => toastStore.dismiss(item.id)} aria-label="Dismiss" className="rounded p-0.5 text-muted transition hover:text-text">
        <X size={16} />
      </button>
    </div>
  );
}

/** Bottom-right toast stack. */
export function Toaster() {
  const { active } = useToastState();
  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-[70] flex w-[340px] max-w-[calc(100vw-2rem)] flex-col gap-2" aria-live="polite">
      {active.map((t) => (
        <ToastView key={t.id} item={t} />
      ))}
    </div>
  );
}

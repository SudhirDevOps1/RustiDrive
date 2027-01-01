import { AlertTriangle, Loader2, RefreshCw, WifiOff, type LucideIcon } from "lucide-react";
import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/utils";
import { Button } from "./Button";

export type Tone = "neutral" | "accent" | "success" | "warning" | "danger";

const TONES: Record<Tone, string> = {
  neutral: "border-border bg-panel-2 text-muted",
  accent: "border-accent-b/30 bg-accent/15 text-accent",
  success: "border-success/30 bg-success/10 text-success",
  warning: "border-warning/30 bg-warning/10 text-warning",
  danger: "border-danger/30 bg-danger/10 text-danger",
};

const DOTS: Record<Tone, string> = {
  neutral: "bg-muted",
  accent: "bg-accent",
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger",
};

export function Card({ className, children, ...rest }: { className?: string; children: ReactNode } & HTMLAttributes<HTMLDivElement>) {
  return (
    <div className={cn("card", className)} {...rest}>
      {children}
    </div>
  );
}

export function Badge({ tone = "neutral", dot, className, children }: { tone?: Tone; dot?: boolean; className?: string; children: ReactNode }) {
  return (
    <span className={cn("inline-flex h-6 items-center gap-1.5 rounded-full border px-2 text-xs font-medium whitespace-nowrap", TONES[tone], className)}>
      {dot && <span className={cn("h-1.5 w-1.5 rounded-full", DOTS[tone])} />}
      {children}
    </span>
  );
}

export function PageHeader({ title, description, actions }: { title: string; description?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="mb-5 flex flex-wrap items-start justify-between gap-3">
      <div className="min-w-0">
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
        {description && <p className="mt-1 max-w-2xl text-sm text-muted">{description}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}

export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
  return <h3 className={cn("text-xs font-semibold tracking-wider text-muted uppercase", className)}>{children}</h3>;
}

export function Skeleton({ className }: { className?: string }) {
  return <div className={cn("skeleton", className)} aria-hidden="true" />;
}

export function Spinner({ size = 18, className }: { size?: number; className?: string }) {
  return <Loader2 size={size} className={cn("animate-spin text-muted", className)} aria-label="Loading" />;
}

export function EmptyState({ icon: Icon, title, description, action, className }: { icon: LucideIcon; title: string; description?: ReactNode; action?: ReactNode; className?: string }) {
  return (
    <div className={cn("flex flex-col items-center justify-center rounded-xl border border-dashed border-border px-6 py-12 text-center", className)}>
      <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-xl bg-accent/10 text-accent">
        <Icon size={22} />
      </div>
      <h3 className="text-md font-semibold">{title}</h3>
      {description && <p className="mt-1 max-w-sm text-sm text-muted">{description}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}

/** Error / offline state with a retry button. */
export function ErrorState({ message, onRetry, offline, title }: { message: string; onRetry?: () => void; offline?: boolean; title?: string }) {
  const Icon = offline ? WifiOff : AlertTriangle;
  return (
    <div className="flex flex-col items-center justify-center rounded-xl border border-danger/30 bg-danger/5 px-6 py-10 text-center" role="alert">
      <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-xl bg-danger/10 text-danger">
        <Icon size={22} />
      </div>
      <h3 className="text-md font-semibold">{title ?? (offline ? "You appear to be offline" : "Something went wrong")}</h3>
      <p className="mt-1 max-w-md break-words text-sm text-muted">{message}</p>
      {onRetry && (
        <Button className="mt-4" icon={<RefreshCw size={16} />} onClick={onRetry}>
          Retry
        </Button>
      )}
    </div>
  );
}

export function Stat({ label, value, sub, className }: { label: string; value: ReactNode; sub?: ReactNode; className?: string }) {
  return (
    <div className={cn("rounded-xl border border-border bg-panel-2/60 px-4 py-3", className)}>
      <div className="text-xs font-medium text-muted">{label}</div>
      <div className="tnum mt-1 text-lg font-semibold">{value}</div>
      {sub && <div className="mt-0.5 text-xs text-muted">{sub}</div>}
    </div>
  );
}

const BAR: Record<Tone, string> = {
  neutral: "bg-muted",
  accent: "bg-gradient-to-r from-accent to-accent-b",
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger",
};

/** Progress bar; pass `null` for an indeterminate bar. */
export function ProgressBar({ value, tone = "accent", className }: { value: number | null; tone?: Tone; className?: string }) {
  if (value === null) {
    return (
      <div className={cn("h-1.5 w-full overflow-hidden rounded-full bg-panel-2", className)} role="progressbar" aria-label="In progress">
        <div className="bar-indeterminate h-full w-1/3 rounded-full bg-gradient-to-r from-accent to-accent-b" />
      </div>
    );
  }
  const pct = Math.max(0, Math.min(100, value));
  return (
    <div className={cn("h-1.5 w-full overflow-hidden rounded-full bg-panel-2", className)} role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
      <div
        className={cn("h-full rounded-full transition-[width] duration-300 ease-out", BAR[tone])}
        style={{ width: `${pct}%` }}
      />
    </div>
  );
}

/** Two-column definition list used by detail panels. */
export function KeyValue({ items, className }: { items: Array<{ label: string; value: ReactNode }>; className?: string }) {
  return (
    <dl className={cn("grid grid-cols-[112px_minmax(0,1fr)] gap-x-3 gap-y-2 text-sm", className)}>
      {items.map((it) => (
        <div key={it.label} className="contents">
          <dt className="truncate text-muted">{it.label}</dt>
          <dd className="min-w-0 break-words text-text">{it.value}</dd>
        </div>
      ))}
    </dl>
  );
}

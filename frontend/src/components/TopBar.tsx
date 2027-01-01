import { useEffect, useRef, useState } from "react";
import { Bell, CheckCircle2, HardDrive, Info, Monitor, Moon, Sun, TriangleAlert, X, type LucideIcon } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { toast, toastStore, useToastState, type ToastItem, type ToastKind } from "../hooks/useToast";
import { cn, goToSettings, nextTheme } from "../lib/utils";
import { relTime } from "../lib/format";
import { Badge } from "./Card";
import { IconButton } from "./Button";
import { UpdateBadge } from "./UpdateBadge";

const THEME_ICON: Record<string, LucideIcon> = { dark: Moon, light: Sun, system: Monitor };
const THEME_LABEL: Record<string, string> = { dark: "Dark", light: "Light", system: "System" };

/** App identity, provider and mount status, update badge, theme toggle and the notification bell. */
export function TopBar() {
  const d = useAppData();
  const theme = d.settings?.theme ?? "dark";
  const ThemeIcon = THEME_ICON[theme] ?? Moon;

  const cycleTheme = async () => {
    const next = nextTheme(theme);
    const issues = await d.patchSettings({ theme: next });
    if (issues.length > 0) toast("error", "Theme not saved", issues[0]);
  };

  return (
    <header className="flex h-14 shrink-0 items-center gap-3 border-b border-border bg-panel/70 px-4 backdrop-blur">
      <div className="flex items-center gap-2.5">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-gradient-to-br from-accent to-accent-b text-white shadow-sm shadow-accent/30">
          <HardDrive size={16} />
        </div>
        <span className="text-md font-semibold tracking-tight">RustiDrive</span>
        {d.info ? (
          <span className="rounded-full border border-border bg-panel-2 px-2 py-0.5 font-mono text-2xs text-muted">v{d.info.version}</span>
        ) : (
          <span className="h-5 w-12 animate-pulse rounded-full bg-panel-2" aria-hidden="true" />
        )}
      </div>

      <div className="h-5 w-px bg-border" />

      <div className="flex min-w-0 items-center gap-2">
        <Badge tone="accent">{providerLabel(d.storage?.provider ?? d.account?.provider ?? d.info?.provider)}</Badge>
        <MountPill />
        <UpdateBadge />
      </div>

      <div className="flex-1" />

      <IconButton
        label={`Theme: ${THEME_LABEL[theme] ?? theme}. Switch to ${THEME_LABEL[nextTheme(theme)]}`}
        icon={<ThemeIcon size={18} />}
        onClick={() => void cycleTheme()}
      />
      <NotificationBell />
    </header>
  );
}

function providerLabel(provider: string | undefined): string {
  const p = (provider ?? "").toLowerCase();
  if (p.includes("premium")) return "Telegram Premium";
  if (p === "telegram") return "Telegram";
  if (p === "local") return "Local storage";
  return provider ? provider : "Provider";
}

/** Mounted / not mounted / offline pill; opens the virtual drive settings. */
function MountPill() {
  const d = useAppData();
  const mounted = d.mount?.mounted ?? false;
  const tone = d.offline ? "danger" : mounted ? "success" : d.mount?.error ? "warning" : "neutral";
  const label = d.offline ? "Offline" : mounted ? `Mounted at ${d.mount?.mountPoint}` : "Drive not mounted";
  return (
    <button
      type="button"
      title={d.mount?.error ?? "Virtual drive settings"}
      onClick={() => goToSettings("virtual-drive")}
      className={cn(
        "flex h-6 items-center gap-1.5 rounded-full border px-2.5 text-xs font-medium transition duration-150 hover:brightness-110",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70",
        TONE_CLASS[tone],
      )}
    >
      <span className={cn("h-1.5 w-1.5 rounded-full", DOT_CLASS[tone])} />
      {label}
    </button>
  );
}

const TONE_CLASS = {
  neutral: "border-border bg-panel-2 text-muted",
  success: "border-success/30 bg-success/10 text-success",
  warning: "border-warning/30 bg-warning/10 text-warning",
  danger: "border-danger/30 bg-danger/10 text-danger",
};
const DOT_CLASS = { neutral: "bg-muted", success: "bg-success", warning: "bg-warning", danger: "bg-danger" };

const RECENT_ICON: Record<ToastKind, LucideIcon> = { info: Info, success: CheckCircle2, warning: TriangleAlert, error: TriangleAlert };
const RECENT_COLOR: Record<ToastKind, string> = {
  info: "text-accent",
  success: "text-success",
  warning: "text-warning",
  error: "text-danger",
};

/** Bell listing the latest toasts. */
function NotificationBell() {
  const { recent } = useToastState();
  const [open, setOpen] = useState(false);
  const [, tick] = useState(0);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const id = window.setInterval(() => tick((n) => n + 1), 30_000);
    const onDown = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div ref={root} className="relative">
      <IconButton label={recent.length > 0 ? `Notifications (${recent.length})` : "Notifications"} icon={<Bell size={18} />} active={open} onClick={() => setOpen((o) => !o)} />
      {recent.length > 0 && (
        <span className="pointer-events-none absolute top-0.5 right-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-accent px-1 text-[10px] font-semibold text-white">
          {recent.length > 9 ? "9+" : recent.length}
        </span>
      )}
      {open && (
        <div className="absolute top-11 right-0 z-30 w-[340px] animate-pop rounded-xl border border-border bg-panel p-2 shadow-pop">
          <div className="flex items-center justify-between px-2 py-1">
            <span className="text-sm font-semibold">Notifications</span>
            <IconButton label="Clear notifications" icon={<X size={14} />} onClick={() => toastStore.clearRecent()} />
          </div>
          <div className="max-h-80 overflow-y-auto">
            {recent.length === 0 ? (
              <p className="px-2 py-6 text-center text-xs text-muted">No notifications yet.</p>
            ) : (
              recent.map((t) => <RecentRow key={t.id} item={t} />)
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function RecentRow({ item }: { item: ToastItem }) {
  const Icon = RECENT_ICON[item.kind];
  return (
    <div className="flex items-start gap-2.5 rounded-lg px-2 py-2 transition hover:bg-panel-2">
      <Icon size={16} className={cn("mt-0.5 shrink-0", RECENT_COLOR[item.kind])} />
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-medium">{item.title}</div>
        {item.message && <div className="truncate text-xs text-muted">{item.message}</div>}
        <div className="text-2xs text-muted">{relTime(item.at)}</div>
      </div>
    </div>
  );
}

import type { ReactNode } from "react";
import { LockKeyhole, LockKeyholeOpen, Settings, ShieldCheck } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { cn, errMsg, goToSettings, NAV_ITEMS, type PageId } from "../lib/utils";
import { fmtBytes, initials, plural } from "../lib/format";
import { StorageRing } from "./charts";

/** Primary navigation with the storage ring, account chip and vault lock at the bottom. */
export function Sidebar({ page, onNavigate }: { page: PageId; onNavigate: (p: PageId) => void }) {
  const d = useAppData();
  const signedIn = d.account?.state === "ready" && !!d.account?.user;
  const name = d.account?.user?.name || d.account?.user?.username || "";

  return (
    <aside className="flex w-[232px] shrink-0 flex-col border-r border-border bg-panel/60">
      <nav className="flex-1 space-y-0.5 overflow-y-auto p-3" aria-label="Main">
        {NAV_ITEMS.map((item) => {
          const active = item.id === page;
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              type="button"
              aria-current={active ? "page" : undefined}
              onClick={() => onNavigate(item.id)}
              className={cn(
                "flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-sm transition duration-150",
                "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70",
                active ? "bg-accent/15 font-medium text-accent" : "text-muted hover:bg-panel-2 hover:text-text",
              )}
            >
              <Icon size={18} className="shrink-0" />
              <span className="truncate">{item.label}</span>
            </button>
          );
        })}
      </nav>

      <div className="space-y-3 border-t border-border p-3">
        <button
          type="button"
          onClick={() => onNavigate("storage")}
          className="flex w-full items-center gap-3 rounded-xl border border-border bg-panel-2/60 p-2.5 text-left transition duration-150 hover:border-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70"
          title="Storage analytics"
        >
          <StorageRing used={d.storage?.usedBytes ?? 0} size={46} stroke={5} label="" />
          <div className="min-w-0">
            <div className="tnum text-sm font-semibold">{d.storage ? fmtBytes(d.storage.usedBytes) : "—"}</div>
            <div className="truncate text-xs text-muted">
              {d.storage ? `${plural(d.storage.fileCount, "file")} · ${providerLabel(d.storage.provider)}` : "Storage usage"}
            </div>
          </div>
        </button>

        <button
          type="button"
          onClick={() => goToSettings("account")}
          className="flex w-full items-center gap-2.5 rounded-xl p-2 text-left transition duration-150 hover:bg-panel-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70"
          title="Telegram account settings"
        >
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-gradient-to-br from-accent to-accent-b text-xs font-semibold text-white">
            {signedIn ? initials(name) : <Settings size={14} />}
          </span>
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{signedIn ? name : "Local-only mode"}</span>
            <span className="block truncate text-xs text-muted">{signedIn ? `@${d.account?.user?.username ?? "telegram"}` : "Sign in to Telegram"}</span>
          </span>
        </button>

        <VaultButton />
      </div>
    </aside>
  );
}

function providerLabel(p: string | undefined): string {
  const v = (p ?? "").toLowerCase();
  return v.includes("premium") ? "Premium" : v === "telegram" ? "Telegram" : v === "local" ? "Local" : p ?? "";
}

function VaultButton() {
  const d = useAppData();
  const vault = d.vault;
  if (!vault) return <div className="skeleton h-9 w-full" aria-hidden="true" />;

  if (!vault.created) {
    return (
      <SidebarAction
        icon={<ShieldCheck size={16} />}
        label="Create a vault"
        hint="Encrypt cached files"
        onClick={() => goToSettings("encryption")}
      />
    );
  }

  const lock = async () => {
    try {
      await ipc.vaultLock();
      await d.reloadVault();
      toast("success", "Vault locked");
    } catch (e) {
      toast("error", "Could not lock the vault", errMsg(e));
    }
  };

  return vault.unlocked ? (
    <SidebarAction icon={<LockKeyhole size={16} />} label="Lock vault" hint="Block access now" onClick={() => void lock()} />
  ) : (
    <SidebarAction icon={<LockKeyholeOpen size={16} />} label="Vault locked" hint="Unlock to continue" onClick={() => goToSettings("encryption")} />
  );
}

function SidebarAction({ icon, label, hint, onClick }: { icon: ReactNode; label: string; hint: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center gap-2.5 rounded-xl border border-border p-2 text-left transition duration-150 hover:border-muted hover:bg-panel-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70"
    >
      <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-panel-2 text-accent">{icon}</span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm font-medium">{label}</span>
        <span className="block truncate text-xs text-muted">{hint}</span>
      </span>
    </button>
  );
}


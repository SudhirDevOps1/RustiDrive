import type { ReactNode } from "react";
import { ArrowRight, FolderPlus, LockKeyhole, RefreshCw, ShieldCheck, Upload } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { useTransfers } from "../hooks/useTransfers";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { errMsg, goToFolder, goToSettings, navigate } from "../lib/utils";
import { fmtBytes, fmtSpeed, joinPath, plural, relTime } from "../lib/format";
import type { SyncReport } from "../lib/types";
import { Button, IconButton } from "../components/Button";
import { Badge, Card, PageHeader, ProgressBar, SectionLabel, Skeleton, Stat } from "../components/Card";
import { Kbd } from "../components/Input";
import { invalidName, usePrompt } from "../components/Modal";
import { StorageRing } from "../components/charts";
import { FileIcon } from "../components/FileIcon";
import { VaultCard } from "../components/VaultCard";
import { DevicesList } from "../components/DevicesList";
import { useNodeActions } from "../hooks/useNodeActions";

/** Dashboard: storage, recent files, quick actions, transfers, sync, security, devices, account, provider. */
export function HomePage() {
  const d = useAppData();
  const feed = useTransfers();
  const recent = useAsync(ipc.driveRecent, [d.locked]);
  const actions = useNodeActions(async () => undefined);
  const { dialog, prompt } = usePrompt();
  const vault = d.vault;
  const signedIn = d.account?.state === "ready" && !!d.account?.user;

  const newFolder = async () => {
    const name = await prompt({ title: "New folder", label: "Folder name", defaultValue: "New folder", confirmLabel: "Create", validate: invalidName });
    if (name === null) return;
    try {
      await ipc.driveMkdir(joinPath("/", name));
      toast("success", `Folder "${name}" created`, undefined, { label: "Open folder", run: () => goToFolder(`/${name}`) });
      await d.reloadStorage();
    } catch (e) {
      toast("error", "Folder not created", errMsg(e));
    }
  };

  const syncNow = async () => {
    try {
      const report = await ipc.syncNow();
      toast("success", "Sync complete", summarize(report));
      await Promise.all([d.reloadSync(), d.reloadStorage()]);
    } catch (e) {
      toast("error", "Sync failed", errMsg(e));
    }
  };

  const lockVault = async () => {
    if (!vault?.created) {
      goToSettings("encryption");
      return;
    }
    try {
      await ipc.vaultLock();
      await d.reloadVault();
      toast("success", "Vault locked");
    } catch (e) {
      toast("error", "Could not lock the vault", errMsg(e));
    }
  };

  const storage = d.storage;
  const active = feed.items.filter((t) => t.state === "active" || t.state === "queued" || t.state === "paused");
  const recentFiles = (recent.data ?? []).filter((n) => n.kind === "file").slice(0, 6);

  return (
    <div className="h-full overflow-y-auto pr-1">
      <PageHeader
        title={`Hello${signedIn && d.account?.user?.name ? `, ${d.account.user.name.split(" ")[0]}` : ""}`}
        description="Here is what is happening with your drive."
        actions={
          <>
            <Kbd>Ctrl</Kbd>
            <Kbd>K</Kbd>
            <span className="text-xs text-muted">to search</span>
          </>
        }
      />

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2 xl:grid-cols-3">
        {/* Storage */}
        <Card className="p-5 xl:col-span-1">
          <SectionLabel className="mb-3">Storage</SectionLabel>
          {d.storageLoading && !storage ? (
            <div className="flex items-center gap-5">
              <Skeleton className="h-[132px] w-[132px] rounded-full" />
              <div className="flex-1 space-y-2">
                <Skeleton className="h-5 w-24" />
                <Skeleton className="h-4 w-32" />
                <Skeleton className="h-4 w-28" />
              </div>
            </div>
          ) : storage ? (
            <>
              <StorageRing used={storage.usedBytes} />
              <div className="tnum mt-4 grid grid-cols-2 gap-2 text-sm">
                <div>
                  <div className="text-muted text-xs">Files</div>
                  <div className="font-semibold">{plural(storage.fileCount, "file")}</div>
                </div>
                <div>
                  <div className="text-muted text-xs">Folders</div>
                  <div className="font-semibold">{plural(storage.folderCount, "folder")}</div>
                </div>
                <div>
                  <div className="text-muted text-xs">Largest part</div>
                  <div className="font-semibold">{fmtBytes(storage.partLimitBytes)}</div>
                </div>
                <div>
                  <div className="text-muted text-xs">Plan</div>
                  <div className="font-semibold">{storage.premium ? "Premium" : "Standard"}</div>
                </div>
              </div>
              <p className="mt-3 text-xs leading-relaxed text-muted">{storage.note || "The provider does not report a total quota; the ring is scaled to the next round size above what this account stores."}</p>
              <Button size="sm" className="mt-3" onClick={() => navigate("storage")} icon={<ArrowRight size={14} />}>
                Storage analytics
              </Button>
            </>
          ) : (
            <p className="text-sm text-muted">Storage information is not available yet.</p>
          )}
        </Card>

        {/* Quick actions */}
        <Card className="p-5">
          <SectionLabel className="mb-3">Quick actions</SectionLabel>
          <div className="grid grid-cols-2 gap-2">
            <QuickAction icon={<Upload size={18} />} label="Upload files" description="To the drive root" onClick={() => void actions.upload("/", "files")} />
            <QuickAction icon={<FolderPlus size={18} />} label="New folder" description="At the current level" onClick={() => void newFolder()} />
            <QuickAction icon={<RefreshCw size={18} />} label="Sync now" description={d.sync?.inProgress ? "Sync in progress" : "Push and pull"} onClick={() => void syncNow()} />
            <QuickAction icon={vault?.created ? <LockKeyhole size={18} /> : <ShieldCheck size={18} />} label={vault?.created ? "Lock vault" : "Set up vault"} description={vault?.created ? "Lock instantly" : "Encrypt cached files"} onClick={() => void lockVault()} />
          </div>
          <div className="mt-4">
            <SectionLabel className="mb-2">Active transfers</SectionLabel>
            {active.length === 0 ? (
              <p className="text-sm text-muted">Nothing is transferring right now.</p>
            ) : (
              <ul className="space-y-2">
                {active.slice(0, 3).map((t) => (
                  <li key={t.id} className="rounded-lg border border-border bg-panel-2/60 px-3 py-2">
                    <div className="flex items-center justify-between gap-2 text-sm">
                      <span className="truncate">{t.kind === "upload" ? "Uploading" : "Downloading"} · {t.path.split("/").pop()}</span>
                      <span className="tnum text-xs text-muted">{Math.round((t.bytesDone / Math.max(1, t.total)) * 100)}%</span>
                    </div>
                    <ProgressBar value={(t.bytesDone / Math.max(1, t.total)) * 100} className="mt-2" />
                  </li>
                ))}
              </ul>
            )}
            <div className="mt-3 flex items-center gap-4 text-xs text-muted">
              <span className="tnum">Up {fmtSpeed(feed.upBps)}</span>
              <span className="tnum">Down {fmtSpeed(feed.downBps)}</span>
              <span className="tnum">{feed.queuedCount} queued</span>
              <Button size="sm" variant="ghost" className="ml-auto" onClick={() => navigate("transfers")} icon={<ArrowRight size={14} />}>
                All transfers
              </Button>
            </div>
          </div>
        </Card>

        {/* Sync */}
        <Card className="p-5">
          <SectionLabel className="mb-3">Synchronization</SectionLabel>
          {d.sync ? (
            <div className="space-y-3">
              <div className="flex items-center gap-2">
                <Badge tone={d.sync.inProgress ? "accent" : d.offline ? "danger" : "success"} dot>
                  {d.offline ? "Offline" : d.sync.inProgress ? "Syncing" : "Up to date"}
                </Badge>
                <span className="text-xs text-muted">Last sync {relTime(d.sync.lastSync)}</span>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <Stat label="Pending changes" value={d.sync.pendingChanges} />
                <Stat label="Revision" value={d.sync.revision ?? "—"} />
              </div>
              <Button onClick={() => void syncNow()} icon={<RefreshCw size={16} />} loading={d.sync.inProgress}>
                Sync now
              </Button>
            </div>
          ) : (
            <Skeleton className="h-28 w-full" />
          )}
        </Card>

        {/* Security */}
        <Card className="p-5">
          <SectionLabel className="mb-3">Security</SectionLabel>
          <VaultCard />
        </Card>

        {/* Account & provider */}
        <Card className="p-5">
          <SectionLabel className="mb-3">Account</SectionLabel>
          {d.account ? (
            <div className="space-y-3">
              <div className="flex items-center gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-full bg-gradient-to-br from-accent to-accent-b text-sm font-semibold text-white">
                  {signedIn ? (d.account.user?.name ?? "?").slice(0, 2).toUpperCase() : "—"}
                </div>
                <div className="min-w-0">
                  <div className="truncate font-medium">{signedIn ? d.account.user?.name : "Local-only mode"}</div>
                  <div className="truncate text-xs text-muted">{signedIn ? `Channel "${d.account.channelTitle}"` : "Sign in to use your Telegram channel"}</div>
                </div>
              </div>
              <div className="grid grid-cols-2 gap-2 text-sm">
                <div>
                  <div className="text-xs text-muted">Provider</div>
                  <div>{d.account.provider}</div>
                </div>
                <div>
                  <div className="text-xs text-muted">Virtual drive</div>
                  <div className="flex items-center gap-1.5">
                    <span className={`h-2 w-2 rounded-full ${d.mount?.mounted ? "bg-success" : "bg-muted"}`} />
                    {d.mount?.mounted ? d.mount.mountPoint : "Not mounted"}
                  </div>
                </div>
              </div>
              <Button size="sm" onClick={() => goToSettings("account")}>
                {signedIn ? "Manage account" : "Sign in"}
              </Button>
            </div>
          ) : (
            <Skeleton className="h-24 w-full" />
          )}
        </Card>

        {/* Devices */}
        <Card className="p-5">
          <div className="mb-3 flex items-center justify-between">
            <SectionLabel>Devices</SectionLabel>
            <IconButton label="Open devices" icon={<ArrowRight size={16} />} onClick={() => navigate("devices")} />
          </div>
          <DevicesList devices={(d.sync?.devices ?? []).slice(0, 3)} loading={!d.sync} />
        </Card>
      </div>

      {/* Recent files */}
      <Card className="mt-4 p-5">
        <div className="mb-3 flex items-center justify-between">
          <SectionLabel>Recent files</SectionLabel>
          <Button size="sm" variant="ghost" icon={<ArrowRight size={14} />} onClick={() => navigate("recent")}>
            See all
          </Button>
        </div>
        {recent.loading ? (
          <div className="space-y-2" aria-busy="true">
            {Array.from({ length: 4 }, (_, i) => (
              <Skeleton key={i} className="h-10 w-full" />
            ))}
          </div>
        ) : recent.error ? (
          <p className="text-sm text-danger">{recent.error}</p>
        ) : recentFiles.length === 0 ? (
          <p className="text-sm text-muted">No files yet. Upload something to get started.</p>
        ) : (
          <ul className="divide-y divide-border">
            {recentFiles.map((n) => (
              <li key={n.id}>
                <button type="button" onClick={() => goToFolder(n.parent)} className="flex w-full items-center gap-3 rounded-lg px-2 py-2 text-left transition hover:bg-panel-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70">
                  <FileIcon node={n} />
                  <span className="min-w-0 flex-1 truncate text-sm">{n.name}</span>
                  <span className="hidden text-xs text-muted sm:inline">{n.parent === "/" ? "My Drive" : n.parent}</span>
                  <span className="tnum w-20 text-right text-xs text-muted">{fmtBytes(n.size)}</span>
                  <span className="w-24 text-right text-xs text-muted">{relTime(n.mtime)}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </Card>

      <div className="h-6" />
      {dialog}
    </div>
  );
}

function QuickAction({ icon, label, description, onClick }: { icon: ReactNode, label: string; description: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex items-center gap-3 rounded-xl border border-border bg-panel-2/60 p-3 text-left transition duration-150 hover:border-muted hover:bg-panel-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70"
    >
      <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-accent">{icon}</span>
      <span className="min-w-0">
        <span className="block truncate text-sm font-medium">{label}</span>
        <span className="block text-xs leading-snug text-muted">{description}</span>
      </span>
    </button>
  );
}

function summarize(r: SyncReport): string {
  return `Applied ${r.applied}, published ${r.published}, conflicts ${r.conflicts}, deleted ${r.deleted}, found remotely ${r.remoteFound}.`;
}


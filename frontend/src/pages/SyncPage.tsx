import { useState } from "react";
import { RefreshCw } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { errMsg, goToSettings } from "../lib/utils";
import { fmtDuration, relTime } from "../lib/format";
import type { ConflictChoice, SyncReport } from "../lib/types";
import { Badge, Card, PageHeader, SectionLabel, Stat, type Tone } from "../components/Card";
import { Button } from "../components/Button";
import { useConfirm } from "../components/Modal";
import { FileIcon } from "../components/FileIcon";
import { DevicesList } from "../components/DevicesList";

function describeReport(r: SyncReport): string {
  return `Applied ${r.applied}, published ${r.published}, conflicts ${r.conflicts}, deleted ${r.deleted}, found remotely ${r.remoteFound} in ${fmtDuration((r.finishedAt - r.startedAt) / 1000)}.`;
}

function SyncCard({ onSynced }: { onSynced?: () => Promise<void> }) {
  const d = useAppData();
  const { dialog, confirm } = useConfirm();
  const [busy, setBusy] = useState<"sync" | "rebuild" | null>(null);

  const sync = async () => {
    setBusy("sync");
    try {
      const report = await ipc.syncNow();
      toast("success", "Sync complete", describeReport(report));
      await Promise.all([d.reloadSync(), d.reloadStorage()]);
      await onSynced?.();
    } catch (e) {
      toast("error", "Sync failed", errMsg(e));
    } finally {
      setBusy(null);
    }
  };

  const rebuild = async () => {
    const ok = await confirm({
      title: "Rebuild the index from the channel?",
      message: "The local index is rebuilt from the remote channel. This can take a while on large drives. Local-only pending changes may be reported as conflicts.",
      confirmLabel: "Rebuild index",
      tone: "primary",
    });
    if (!ok) return;
    setBusy("rebuild");
    try {
      const report = await ipc.syncRebuildIndex();
      toast("success", "Index rebuilt", describeReport(report));
      await d.reloadSync();
    } catch (e) {
      toast("error", "Rebuild failed", errMsg(e));
    } finally {
      setBusy(null);
    }
  };

  const s = d.sync;
  return (
    <Card className="p-5">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <SectionLabel>Status</SectionLabel>
        <div className="flex gap-2">
          <Button size="sm" icon={<RefreshCw size={14} />} onClick={() => void rebuild()} loading={busy === "rebuild"}>
            Rebuild index
          </Button>
          <Button size="sm" variant="primary" icon={<RefreshCw size={14} />} onClick={() => void sync()} loading={busy === "sync"}>
            Sync now
          </Button>
        </div>
      </div>
      {!s ? (
        <div className="grid grid-cols-2 gap-2">
          <div className="skeleton h-16" />
          <div className="skeleton h-16" />
        </div>
      ) : (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone={(d.offline ? "danger" : s.inProgress ? "accent" : s.pendingChanges > 0 ? "warning" : "success") as Tone} dot>
              {d.offline ? "Offline" : s.inProgress ? "Syncing" : s.pendingChanges > 0 ? "Changes pending" : "Up to date"}
            </Badge>
            <span className="text-xs text-muted">Last sync {relTime(s.lastSync)}</span>
          </div>
          <div className="grid grid-cols-2 gap-2">
            <Stat label="Pending changes" value={s.pendingChanges} />
            <Stat label="Revision" value={s.revision ?? "—"} sub={`Provider: ${s.provider}`} />
          </div>
        </div>
      )}
      {dialog}
    </Card>
  );
}

/** Conflicts detected by the sync engine; each is resolved with drive_resolve_conflict. */
function ConflictsCard() {
  const conflicts = useAsync(ipc.driveConflicts, []);
  const { dialog, confirm } = useConfirm();
  const [busyPath, setBusyPath] = useState<string | null>(null);

  const resolve = async (path: string, keep: ConflictChoice) => {
    const ok = await confirm({
      title: `Keep the ${keep} version?`,
      message: keep === "both" ? "Both copies are kept as separate files." : keep === "local" ? "The copy on this device replaces the channel version." : "The channel version replaces the copy on this device.",
      confirmLabel: `Keep ${keep}`,
      tone: "primary",
    });
    if (!ok) return;
    setBusyPath(path);
    try {
      await ipc.driveResolveConflict(path, keep);
      toast("success", "Conflict resolved");
      await conflicts.reload();
    } catch (e) {
      toast("error", "Could not resolve conflict", errMsg(e));
    } finally {
      setBusyPath(null);
    }
  };

  const rows = conflicts.data ?? [];
  return (
    <Card className="p-5">
      <SectionLabel className="mb-3">Conflicts</SectionLabel>
      {conflicts.loading && conflicts.data === null ? (
        <div className="skeleton h-12 w-full" />
      ) : conflicts.error ? (
        <p className="text-sm text-danger">{conflicts.error}</p>
      ) : rows.length === 0 ? (
        <p className="text-sm text-muted">No conflicts. When the same file changes on two devices, it shows up here.</p>
      ) : (
        <ul className="divide-y divide-border rounded-xl border border-border">
          {rows.map((n) => (
            <li key={n.id} className="flex flex-wrap items-center gap-3 px-3 py-2">
              <FileIcon node={n} />
              <div className="min-w-0 flex-1">
                <div className="truncate text-sm">{n.name}</div>
                <div className="truncate text-xs text-muted">{n.parent}</div>
              </div>
              <div className="flex gap-1">
                {(["local", "remote", "both"] as const).map((keep) => (
                  <Button key={keep} size="sm" variant={keep === "local" ? "primary" : "secondary"} loading={busyPath === n.path} onClick={() => void resolve(n.path, keep)}>
                    Keep {keep}
                  </Button>
                ))}
              </div>
            </li>
          ))}
        </ul>
      )}
      {dialog}
    </Card>
  );
}

/** Sync status, manual sync, index rebuild, conflicts and the device list. */
export function SyncPage() {
  const d = useAppData();
  const removeDevice = async (id: string) => {
    try {
      await ipc.devicesRemove(id);
      toast("success", "Device removed");
      await d.reloadSync();
    } catch (e) {
      toast("error", "Could not remove device", errMsg(e));
    }
  };
  return (
    <div className="h-full space-y-4 overflow-y-auto pr-1">
      <PageHeader title="Sync" description="Keep this device and the channel in step." />
      <SyncCard />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card className="p-5">
          <SectionLabel className="mb-3">Devices</SectionLabel>
          <DevicesList devices={d.sync?.devices ?? []} loading={!d.sync} onRemove={removeDevice} />
          <Button size="sm" variant="ghost" className="mt-3" onClick={() => goToSettings("sync")}>
            Sync settings
          </Button>
        </Card>
        <ConflictsCard />
      </div>
    </div>
  );
}

/** Every device that synced with this drive, with removal. */
export function DevicesPage() {
  const d = useAppData();
  const removeDevice = async (id: string) => {
    try {
      await ipc.devicesRemove(id);
      toast("success", "Device removed");
      await d.reloadSync();
    } catch (e) {
      toast("error", "Could not remove device", errMsg(e));
    }
  };
  return (
    <div className="h-full space-y-4 overflow-y-auto pr-1">
      <PageHeader title="Devices" description="Devices that have synced with this drive. Removing one blocks it from syncing until it signs in again." />
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
        <div className="xl:col-span-2">
          <DevicesList devices={d.sync?.devices ?? []} loading={!d.sync} onRemove={removeDevice} />
        </div>
        <Card className="p-5">
          <SectionLabel className="mb-3">Telegram sessions</SectionLabel>
          <p className="text-sm text-muted">Telegram sessions are managed separately from sync devices. Review and terminate them from the account settings.</p>
          <Button size="sm" className="mt-3" onClick={() => goToSettings("account")}>
            Manage sessions
          </Button>
        </Card>
      </div>
    </div>
  );
}


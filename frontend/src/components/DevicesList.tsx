import { MonitorSmartphone, Trash2 } from "lucide-react";
import { useConfirm } from "./Modal";
import { Button } from "./Button";
import { Badge, Skeleton } from "./Card";
import { relTime } from "../lib/format";
import type { Device } from "../lib/types";

/** Devices known to the sync index, with per-device removal (devices_remove). */
export function DevicesList({ devices, loading, onRemove }: { devices: Device[]; loading: boolean; onRemove?: (id: string) => Promise<void> }) {
  const { dialog, confirm } = useConfirm();

  const remove = async (device: Device) => {
    const ok = await confirm({
      title: "Remove this device?",
      message: (
        <>
          <span className="font-medium text-text">{device.name}</span> will be removed from the sync index. It must sign in again to access the drive from
          that device.
        </>
      ),
      confirmLabel: "Remove device",
    });
    if (!ok) return;
    await onRemove?.(device.id);
  };

  if (loading && devices.length === 0) {
    return (
      <div className="space-y-2" aria-busy="true">
        <Skeleton className="h-12 w-full" />
        <Skeleton className="h-12 w-full" />
      </div>
    );
  }

  if (devices.length === 0) {
    return <p className="rounded-xl border border-dashed border-border px-4 py-6 text-center text-sm text-muted">No devices have synced with this drive yet.</p>;
  }

  return (
    <>
      <ul className="divide-y divide-border rounded-xl border border-border">
        {devices.map((device) => (
          <li key={device.id} className="flex items-center gap-3 px-4 py-3">
            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-panel-2 text-accent">
              <MonitorSmartphone size={18} />
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="truncate text-sm font-medium">{device.name}</span>
                {device.removed && <Badge tone="danger">Removed</Badge>}
                {device.sessionHint && <Badge tone="neutral">{device.sessionHint}</Badge>}
              </div>
              <div className="truncate text-xs text-muted">
                {device.os} · added {relTime(device.createdAt)} · last seen {relTime(device.lastSeen)}
              </div>
            </div>
            {!device.removed && (
              <Button size="sm" variant="danger" icon={<Trash2 size={14} />} onClick={() => void remove(device)}>
                Remove
              </Button>
            )}
          </li>
        ))}
      </ul>
      {dialog}
    </>
  );
}

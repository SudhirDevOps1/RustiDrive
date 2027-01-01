import { useEffect, useState } from "react";
import { Files, FolderOpen, HardDrive, Trash2 } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { errMsg, goToFolder, goToSettings } from "../lib/utils";
import { baseName, fmtBytes, plural, relTime } from "../lib/format";
import type { NodeDto, SpeedSample } from "../lib/types";
import { Badge, Card, PageHeader, ProgressBar, SectionLabel, Stat } from "../components/Card";
import { Button } from "../components/Button";
import { useConfirm } from "../components/Modal";
import { BarChart, StorageRing } from "../components/charts";

/** Storage used, file and folder counts, daily transfer bytes, cache usage and duplicate groups. */
export function StoragePage() {
  const d = useAppData();
  const cache = useAsync(ipc.cacheStats, [d.storage]);
  const history = useAsync(ipc.transfersSpeedHistory, []);
  const duplicates = useAsync(ipc.driveDuplicates, [d.storage]);
  const { dialog, confirm } = useConfirm();
  const [verify, setVerify] = useState<{ ok: boolean; corrupt: number[] } | null>(null);

  useEffect(() => {
    void d.reloadStorage();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const clearCache = async () => {
    const ok = await confirm({
      title: "Clear the cache?",
      message: "Local copies are removed from this disk. Pinned files are kept and nothing is deleted from the drive.",
      confirmLabel: "Clear cache",
    });
    if (!ok) return;
    try {
      const n = await ipc.cacheClear();
      toast("success", `Cache cleared (${n} entries)`);
      await cache.reload();
    } catch (e) {
      toast("error", "Cache clear failed", errMsg(e));
    }
  };

  const verifyCache = async () => {
    setVerify(null);
    try {
      setVerify(await ipc.cacheVerify());
    } catch (e) {
      toast("error", "Cache verification failed", errMsg(e));
    }
  };

  const s = d.storage;
  const groups = duplicates.data ?? [];
  const wasted = groups.reduce((a, g) => a + Math.max(0, g.length - 1) * (g[0]?.size ?? 0), 0);
  const samples: SpeedSample[] = history.data ?? [];

  return (
    <div className="h-full space-y-4 overflow-y-auto pr-1">
      <PageHeader title="Storage Analytics" description="What this account stores, how it moves, and what is duplicated." />

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
        <Card className="flex items-center gap-5 p-5 xl:col-span-1">
          {d.storageLoading && !s ? (
            <div className="skeleton h-[132px] w-[132px] rounded-full" />
          ) : (
            <StorageRing used={s?.usedBytes ?? 0} />
          )}
          <div className="min-w-0 flex-1 space-y-2 text-sm">
            <div>
              <div className="text-xs text-muted">Used by provider</div>
              <div className="tnum text-lg font-semibold">{fmtBytes(s?.usedBytes)}</div>
              <div className="text-xs text-muted">{s?.provider}</div>
            </div>
            <ProgressBar value={100} />
            <p className="text-xs leading-relaxed text-muted">
              {s?.note || "The provider does not report a total quota. Total space is whatever the account can store; the ring is scaled to the next round size above current usage."}
            </p>
          </div>
        </Card>

        <div className="grid grid-cols-2 gap-2 xl:col-span-2">
          <Stat label="Files" value={plural(s?.fileCount ?? 0, "file")} sub={`${fmtBytes(s?.usedBytes)} total`} />
          <Stat label="Folders" value={plural(s?.folderCount ?? 0, "folder")} />
          <Stat label="Largest upload part" value={fmtBytes(s?.partLimitBytes)} sub={s?.premium ? "Premium limit" : "Standard limit"} />
          <Stat label="Plan" value={s?.premium ? "Premium" : "Standard"} sub={s?.premium ? "Larger parts and faster uploads" : "Upgrade in Telegram for larger parts"} />
        </div>
      </div>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card className="p-5">
          <SectionLabel className="mb-3">Transferred bytes per day</SectionLabel>
          {history.loading ? (
            <div className="skeleton h-36 w-full" />
          ) : history.error ? (
            <p className="text-sm text-danger">{history.error}</p>
          ) : samples.length === 0 ? (
            <p className="py-8 text-center text-sm text-muted">No transfer history yet. Bytes are recorded per day once transfers run.</p>
          ) : (
            <BarChart samples={samples} />
          )}
        </Card>

        <Card className="p-5">
          <SectionLabel className="mb-3">Local cache</SectionLabel>
          {cache.data ? (
            <>
              <div className="grid grid-cols-2 gap-2">
                <Stat label="Used" value={fmtBytes(cache.data.usedBytes)} sub={`of ${fmtBytes(cache.data.maxBytes)}`} />
                <Stat label="Entries" value={cache.data.entries} sub={`pinned ${fmtBytes(cache.data.pinnedBytes)}`} />
              </div>
              <ProgressBar value={cache.data.maxBytes > 0 ? (cache.data.usedBytes / cache.data.maxBytes) * 100 : 0} className="mt-3" tone={cache.data.encrypted ? "accent" : "warning"} />
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <Badge tone={cache.data.encrypted ? "success" : "warning"}>{cache.data.encrypted ? "Encrypted" : "Not encrypted"}</Badge>
                <Badge tone={cache.data.dirtyBytes > 0 ? "warning" : "neutral"}>{cache.data.dirtyBytes > 0 ? `${fmtBytes(cache.data.dirtyBytes)} unwritten` : "All written"}</Badge>
              </div>
              <div className="mt-3 flex flex-wrap gap-2">
                <Button size="sm" onClick={() => void verifyCache()}>
                  Verify integrity
                </Button>
                <Button size="sm" variant="danger" icon={<Trash2 size={14} />} onClick={() => void clearCache()}>
                  Clear cache
                </Button>
                <Button size="sm" variant="ghost" onClick={() => goToSettings("cache")}>
                  Cache settings
                </Button>
              </div>
              {verify && (
                <p className={`mt-3 rounded-lg border px-3 py-2 text-xs ${verify.ok ? "border-success/30 bg-success/10 text-success" : "border-danger/30 bg-danger/10 text-danger"}`} role="status">
                  {verify.ok ? "All cached files match their checksums." : `${verify.corrupt.length} corrupt entries: ${verify.corrupt.slice(0, 8).join(", ")}`}
                </p>
              )}
            </>
          ) : cache.error ? (
            <p className="text-sm text-danger">{cache.error}</p>
          ) : (
            <div className="skeleton h-20 w-full" />
          )}
        </Card>
      </div>

      <Card className="p-5">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <SectionLabel>Duplicate groups</SectionLabel>
          <span className="text-xs text-muted">
            {groups.length > 0 ? `${plural(groups.length, "group")} · ${fmtBytes(wasted)} in extra copies` : ""}
          </span>
        </div>
        {duplicates.loading && duplicates.data === null ? (
          <div className="space-y-2">
            <div className="skeleton h-12 w-full" />
            <div className="skeleton h-12 w-full" />
          </div>
        ) : duplicates.error ? (
          <p className="text-sm text-danger">{duplicates.error}</p>
        ) : groups.length === 0 ? (
          <p className="text-sm text-muted">No files with identical content were found.</p>
        ) : (
          <ul className="space-y-3">
            {groups.map((g, i) => (
              <li key={i} className="rounded-xl border border-border bg-panel-2/40 p-3">
                <div className="mb-2 flex items-center gap-2 text-sm">
                  <Files size={16} className="text-muted" />
                  <span className="font-medium">{baseName(g[0]?.path ?? "") || "Unnamed"}</span>
                  <span className="text-xs text-muted">
                    {g.length} copies · {fmtBytes(g[0]?.size ?? 0)} each
                  </span>
                </div>
                <ul className="space-y-1">
                  {g.map((n: NodeDto) => (
                    <li key={`${n.id}:${n.path}`} className="flex items-center gap-2 text-xs text-muted">
                      <span className="min-w-0 flex-1 truncate font-mono">{n.path}</span>
                      <span className="tnum shrink-0">{relTime(n.mtime)}</span>
                      <Button size="sm" variant="ghost" icon={<FolderOpen size={12} />} onClick={() => goToFolder(n.parent)}>
                        Open folder
                      </Button>
                    </li>
                  ))}
                </ul>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <div className="flex items-center gap-2 text-xs text-muted">
        <HardDrive size={14} />
        Storage settings
        <Button size="sm" variant="ghost" onClick={() => goToSettings("storage")}>
          Open
        </Button>
      </div>
      {dialog}
    </div>
  );
}

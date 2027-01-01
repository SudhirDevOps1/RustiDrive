import { useEffect, useState } from "react";
import { Pause, Play, RotateCcw, Trash2, Upload, X } from "lucide-react";
import { useAsync } from "../hooks/useAsync";
import { useTransfers } from "../hooks/useTransfers";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { cn, errMsg, navigate } from "../lib/utils";
import { baseName, fmtBytes, fmtDuration, fmtSpeed, plural, relTime } from "../lib/format";
import type { SpeedSample, TransferRecord } from "../lib/types";
import { Badge, EmptyState, PageHeader, ProgressBar, Stat, type Tone } from "../components/Card";
import { Button, IconButton } from "../components/Button";
import { Select } from "../components/Input";
import { useConfirm } from "../components/Modal";
import { Sparkline } from "../components/charts";

type Tab = "upload" | "download" | "completed" | "failed";

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "upload", label: "Uploads" },
  { id: "download", label: "Downloads" },
  { id: "completed", label: "Completed" },
  { id: "failed", label: "Failed" },
];

const PRIORITY = [
  { value: 2, label: "High" },
  { value: 1, label: "Normal" },
  { value: 0, label: "Low" },
];

const STATE_TONE: Record<string, Tone> = { queued: "neutral", active: "accent", paused: "warning", failed: "danger", done: "success", cancelled: "neutral" };

/** Live samples of the aggregate up/down speed for the sparkline (last 60 updates). */
function useLiveSpeed(up: number, down: number): SpeedSample[] {
  const [samples, setSamples] = useState<SpeedSample[]>([]);
  useEffect(() => {
    setSamples((prev) => [...prev, { t: Date.now(), up, down }].slice(-60));
  }, [up, down]);
  return samples;
}

function inTab(t: TransferRecord, tab: Tab): boolean {
  const finished = t.state === "done" || t.state === "cancelled";
  switch (tab) {
    case "upload":
      return t.kind === "upload" && !finished && t.state !== "failed";
    case "download":
      return t.kind === "download" && !finished && t.state !== "failed";
    case "completed":
      return t.state === "done";
    case "failed":
      return t.state === "failed" || t.state === "cancelled";
  }
}

/** Transfers center: per-transfer progress, speed and ETA, controls, priority, overall progress and a speed sparkline. */
export function TransfersPage() {
  const feed = useTransfers();
  const [tab, setTab] = useState<Tab>("upload");
  const { dialog, confirm } = useConfirm();
  const history = useAsync(ipc.transfersSpeedHistory, [feed.doneCount]);

  const rows = feed.items.filter((t) => inTab(t, tab));
  const counts: Record<Tab, number> = {
    upload: feed.items.filter((t) => inTab(t, "upload")).length,
    download: feed.items.filter((t) => inTab(t, "download")).length,
    completed: feed.doneCount,
    failed: feed.items.filter((t) => inTab(t, "failed")).length,
  };

  const live = useLiveSpeed(feed.upBps, feed.downBps);
  const pending = feed.items.filter((t) => t.state === "active" || t.state === "queued" || t.state === "paused");
  const totalBytes = pending.reduce((a, t) => a + t.total, 0);
  const doneBytes = pending.reduce((a, t) => a + t.bytesDone, 0);
  const bothWays = feed.upBps + feed.downBps;
  const eta = bothWays > 0 ? (totalBytes - doneBytes) / bothWays : null;

  const act = async (what: string, fn: () => Promise<unknown>) => {
    try {
      await fn();
    } catch (e) {
      toast("error", `${what} failed`, errMsg(e));
    }
  };

  const clearFinished = async () => {
    const ok = await confirm({ title: "Clear finished transfers?", message: "Completed, failed and cancelled entries are removed from this list. Files on the drive are not affected.", confirmLabel: "Clear" });
    if (!ok) return;
    try {
      const n = await ipc.transfersClearFinished();
      toast("success", `Cleared ${plural(n, "entry")}`);
    } catch (e) {
      toast("error", "Could not clear transfers", errMsg(e));
    }
  };

  const hasFinished = feed.items.some((t) => t.state === "done" || t.state === "failed" || t.state === "cancelled");

  return (
    <div className="flex h-full">
      <div className="flex min-w-0 flex-1 flex-col">
        <PageHeader
          title="Transfers"
          description="Uploads and downloads between this device and the drive."
          actions={
            <>
              <Button onClick={() => void clearFinished()} disabled={!hasFinished}>
                Clear finished
              </Button>
              <Button variant="primary" icon={<Upload size={16} />} onClick={() => navigate("drive")}>
                Upload files
              </Button>
            </>
          }
        />

        <div className="grid grid-cols-2 gap-2 lg:grid-cols-4">
          <Stat label="Overall progress" value={pending.length === 0 ? "—" : `${Math.round((doneBytes / Math.max(1, totalBytes)) * 100)}%`} sub={pending.length ? `${fmtBytes(doneBytes)} of ${fmtBytes(totalBytes)}` : "Nothing pending"} />
          <Stat label="Speed" value={`${fmtSpeed(feed.upBps)} up`} sub={`${fmtSpeed(feed.downBps)} down`} />
          <Stat label="Time remaining" value={fmtDuration(eta)} sub={`${feed.activeCount} active · ${feed.queuedCount} queued`} />
          <Stat label="History (last day)" value={fmtBytes((history.data ?? []).reduce((a, s) => a + s.up + s.down, 0))} sub={history.error ? "History unavailable" : "Uploaded and downloaded bytes"} />
        </div>

        <div className="mt-4 grid grid-cols-1 gap-4 xl:grid-cols-2">
          <div className="card p-4">
            <div className="mb-2 text-xs font-semibold tracking-wider text-muted uppercase">Live speed</div>
            <Sparkline samples={live} format={fmtBytes} />
          </div>
          <div className="card p-4">
            <div className="mb-2 text-xs font-semibold tracking-wider text-muted uppercase">Bytes per day</div>
            {history.loading ? (
              <div className="skeleton h-[72px] w-full" />
            ) : history.error ? (
              <p className="text-xs text-danger">{history.error}</p>
            ) : (history.data ?? []).length === 0 ? (
              <p className="py-6 text-center text-xs text-muted">No transfer history yet. Bytes are recorded per day once transfers run.</p>
            ) : (
              <Sparkline samples={history.data ?? []} format={fmtBytes} />
            )}
          </div>
        </div>

        <div className="mt-4 flex items-center gap-1 border-b border-border" role="tablist">
          {TABS.map((t) => (
            <button
              key={t.id}
              role="tab"
              aria-selected={tab === t.id}
              onClick={() => setTab(t.id)}
              className={cn(
                "-mb-px flex items-center gap-2 border-b-2 px-3 py-2 text-sm transition duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-b/70",
                tab === t.id ? "border-accent-b text-text" : "border-transparent text-muted hover:text-text",
              )}
            >
              {t.label}
              {counts[t.id] > 0 && <span className="tnum rounded-full bg-panel-2 px-1.5 text-2xs text-muted">{counts[t.id]}</span>}
            </button>
          ))}
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto rounded-b-xl">
          {rows.length === 0 ? (
            <EmptyState
              icon={tab === "failed" ? RotateCcw : Upload}
              title={`No ${TABS.find((t) => t.id === tab)?.label.toLowerCase()}`}
              description={tab === "failed" ? "Failed and cancelled transfers show up here with the reason." : "Queued, running and paused items appear here with live progress."}
              action={<Button onClick={() => navigate("drive")}>Open My Drive</Button>}
              className="m-4"
            />
          ) : (
            <ul className="divide-y divide-border">
              {rows.map((t) => (
                <TransferRow key={t.id} t={t} speed={feed.speedOf(t.id)} act={act} />
              ))}
            </ul>
          )}
        </div>
      </div>
      {dialog}
    </div>
  );
}

function TransferRow({ t, speed, act }: { t: TransferRecord; speed: number; act: (what: string, fn: () => Promise<unknown>) => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const done = t.state === "done";
  const failed = t.state === "failed";
  const fraction = t.total > 0 ? t.bytesDone / t.total : null;
  const eta = speed > 0 && fraction !== null ? ((t.total - t.bytesDone) / speed) : null;
  const isUpload = t.kind === "upload";

  const run = (what: string, fn: () => Promise<unknown>) => {
    setBusy(true);
    void act(what, fn).finally(() => setBusy(false));
  };

  return (
    <li className={cn("px-4 py-3 transition", failed && "bg-danger/5")}>
      <div className="flex items-center gap-3">
        <Badge tone={STATE_TONE[t.state] ?? "neutral"} dot>
          {t.state}
        </Badge>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="truncate text-sm font-medium">{isUpload ? "Upload" : "Download"}</span>
            <span className="truncate text-sm text-muted">{baseName(t.path)}</span>
          </div>
          <div className="truncate text-xs text-muted" title={isUpload ? t.local : t.path}>
            {isUpload ? t.local : t.path}
          </div>
          {t.error && <div className="mt-1 text-xs text-danger">{t.error}</div>}
        </div>
        <div className="hidden w-28 text-right text-xs text-muted md:block">
          <div className="tnum">{fmtBytes(t.bytesDone)} / {t.total > 0 ? fmtBytes(t.total) : "?"}</div>
          <div className="tnum">{t.state === "active" ? `${fmtSpeed(speed)} · ETA ${fmtDuration(eta)}` : `created ${relTime(t.createdAt)}`}</div>
        </div>
        <div className="flex items-center gap-1">
          <Select
            aria-label="Priority"
            className="w-28"
            value={String(t.priority)}
            disabled={done}
            onChange={(e) => void act("Priority change", () => ipc.transferSetPriority(t.id, Number(e.target.value)))}
          >
            {PRIORITY.map((p) => (
              <option key={p.value} value={String(p.value)}>
                {p.label}
              </option>
            ))}
            {!PRIORITY.some((p) => p.value === t.priority) && <option value={String(t.priority)}>{t.priority}</option>}
          </Select>
          {t.state === "active" && <IconButton label="Pause" icon={<Pause size={16} />} onClick={() => run("Pause", () => ipc.transferPause(t.id))} disabled={busy} />}
          {t.state === "paused" && <IconButton label="Resume" icon={<Play size={16} />} onClick={() => run("Resume", () => ipc.transferResume(t.id))} disabled={busy} />}
          {t.state === "queued" && <IconButton label="Pause" icon={<Pause size={16} />} onClick={() => run("Pause", () => ipc.transferPause(t.id))} disabled={busy} />}
          {(failed || t.state === "cancelled") && (
            <IconButton label="Retry" icon={<RotateCcw size={16} />} onClick={() => run("Retry", () => ipc.transferRetry(t.id))} disabled={busy} />
          )}
          {!done && <IconButton label="Cancel" icon={<X size={16} />} onClick={() => run("Cancel", () => ipc.transferCancel(t.id))} disabled={busy} />}
          {done && <IconButton label="Clear finished" icon={<Trash2 size={16} />} onClick={() => run("Clear", () => ipc.transfersClearFinished())} disabled={busy} />}
        </div>
      </div>
      <ProgressBar value={done ? 100 : fraction === null ? null : fraction * 100} tone={failed ? "danger" : done ? "success" : "accent"} className="mt-2" />
    </li>
  );
}

import { useEffect, useState } from "react";
import { useAppData } from "../../hooks/useAppData";
import { toast } from "../../hooks/useToast";
import { ipc } from "../../lib/ipc";
import { copyText, errMsg } from "../../lib/utils";
import { fmtBytes } from "../../lib/format";
import type { CacheVerify, MountHealth } from "../../lib/types";
import { Button } from "../Button";
import { Field, Input, NumberField, Select, Textarea } from "../Input";
import { useConfirm } from "../Modal";
import { Badge, Stat } from "../Card";
import { SettingRow, ToggleRow, ValueRow, useSettingsEditor } from "./common";
import { AUTO_LOCK_OPTIONS, VaultCard } from "../VaultCard";

// ------------------------------------------------------------ virtual drive

export function VirtualDriveSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const s = e.draft;
  const isWindows = (d.info?.os ?? "").toLowerCase().includes("windows");
  const [busy, setBusy] = useState<"mount" | "unmount" | null>(null);
  const [health, setHealth] = useState<MountHealth | null>(null);

  useEffect(() => {
    ipc.mountHealth().then(setHealth, () => setHealth(null));
  }, []);

  const run = async (what: "mount" | "unmount", fn: () => Promise<unknown>) => {
    setBusy(what);
    try {
      await fn();
      toast("success", what === "mount" ? "Virtual drive mounted" : "Virtual drive unmounted");
    } catch (err) {
      toast("error", what === "mount" ? "Mounting failed" : "Unmounting failed", errMsg(err));
    } finally {
      await d.reloadMount();
      setBusy(null);
    }
  };

  const mounted = d.mount?.mounted ?? false;

  return (
    <>
      <div className="grid grid-cols-2 gap-2">
        <Stat label="Status" value={mounted ? "Mounted" : "Not mounted"} sub={d.mount?.error ?? undefined} />
        <Stat label="Backend" value={d.mount?.backend ?? "—"} sub={health?.detail ?? undefined} />
      </div>
      <div className="flex gap-2">
        {mounted ? (
          <Button variant="danger" loading={busy === "unmount"} onClick={() => void run("unmount", ipc.unmountDrive)}>
            Unmount
          </Button>
        ) : (
          <Button variant="primary" loading={busy === "mount"} onClick={() => void run("mount", ipc.mountDrive)}>
            Mount now
          </Button>
        )}
        <Button onClick={() => ipc.mountHealth().then(setHealth, () => setHealth(null))}>Re-check health</Button>
      </div>
      <div className="flex flex-wrap gap-2">
        <Badge tone={health ? (health.winfspFound ? "success" : "neutral") : "neutral"} dot>
          {health?.winfspFound ? "WinFsp found" : "WinFsp not found"}
        </Badge>
        {!isWindows && (
          <Badge tone={health ? (health.fuseAvailable ? "success" : "neutral") : "neutral"} dot>
            {health?.fuseAvailable ? "FUSE available" : "FUSE not available"}
          </Badge>
        )}
      </div>
      {isWindows ? (
        <SettingRow title="Drive letter" description="A single letter from A to Z (C is reserved).">
          <Input className="w-20" maxLength={1} value={s.driveLetter} onChange={(ev) => e.update({ driveLetter: ev.target.value.toUpperCase() })} aria-label="Drive letter" />
        </SettingRow>
      ) : (
        <SettingRow title="Mount point" description="Empty directory where the drive appears." stack>
          <Input value={s.mountPoint} onChange={(ev) => e.update({ mountPoint: ev.target.value })} aria-label="Mount point" />
        </SettingRow>
      )}
      <SettingRow title="Drive label" description="Name shown by the file manager.">
        <Input className="w-48" value={s.driveLabel} onChange={(ev) => e.update({ driveLabel: ev.target.value })} aria-label="Drive label" />
      </SettingRow>
      <ToggleRow title="Mount automatically" description="Mount the virtual drive when RustiDrive starts." checked={s.autoMount} onChange={(v) => e.update({ autoMount: v })} />
    </>
  );
}

// -------------------------------------------------------------------- sync

export function SyncSection() {
  const e = useSettingsEditor();
  const s = e.draft;
  return (
    <>
      <ToggleRow title="Sync automatically" description="Publish local changes and pull remote ones on a schedule." checked={s.autoSync} onChange={(v) => e.update({ autoSync: v })} />
      <SettingRow title="Sync interval" description="Minimum 60 seconds.">
        <NumberField ariaLabel="Sync interval" value={s.syncIntervalSecs} min={60} step={30} unit="sec" onChange={(v) => e.update({ syncIntervalSecs: v })} />
      </SettingRow>
    </>
  );
}

// -------------------------------------------------------------- encryption

export function EncryptionSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const s = e.draft;
  const vault = d.vault;
  return (
    <>
      <VaultCard />
      {vault?.created && (
        <ToggleRow title="Protect file and folder names" description="Planned for a later build: name encryption is not active yet, names stay in the local index." checked={false} onChange={() => undefined} disabled />
      )}
      <ToggleRow title="Encrypted cache" description="Encrypt files stored in the local cache." checked={s.encryptedCache} onChange={(v) => e.update({ encryptedCache: v })} />
      <SettingRow title="Lock on sleep" description="Timer-based: the vault re-locks after the chosen idle period because system sleep cannot be detected reliably.">
        <Select value={String(s.autoLockSecs ?? "null")} onChange={(ev) => e.update({ autoLockSecs: ev.target.value === "null" ? null : Number(ev.target.value) })}>
          {AUTO_LOCK_OPTIONS.map((o) => (
            <option key={o.label} value={String(o.value ?? "null")}>
              {o.label}
            </option>
          ))}
        </Select>
      </SettingRow>
      <ToggleRow title="Also lock when the system sleeps" description="Planned for a later build; use the idle timer above for now." checked={false} onChange={() => undefined} disabled />
    </>
  );
}

// ------------------------------------------------------------------- cache

const GB = 1024 ** 3;

export function CacheSection() {
  const e = useSettingsEditor();
  const s = e.draft;
  const [stats, setStats] = useState<{ usedBytes: number; maxBytes: number; entries: number; pinnedBytes: number; dirtyBytes: number; encrypted: boolean } | null>(null);
  const [verify, setVerify] = useState<CacheVerify | null>(null);
  const [busy, setBusy] = useState<"clear" | "verify" | null>(null);
  const { dialog, confirm } = useConfirm();

  const load = () => ipc.cacheStats().then(setStats, () => setStats(null));
  useEffect(() => {
    void load();
  }, []);

  const clear = async () => {
    const ok = await confirm({ title: "Clear the cache?", message: "Downloaded copies are removed from this disk. Pinned (offline) files are kept. Nothing is deleted from the drive.", confirmLabel: "Clear cache" });
    if (!ok) return;
    setBusy("clear");
    try {
      const n = await ipc.cacheClear();
      toast("success", `Cache cleared (${n} entries removed)`);
      await load();
    } catch (err) {
      toast("error", "Cache clear failed", errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  const doVerify = async () => {
    setBusy("verify");
    setVerify(null);
    try {
      setVerify(await ipc.cacheVerify());
    } catch (err) {
      toast("error", "Cache verification failed", errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  const gb = s.cacheLimitBytes / GB;
  const commitLimit = async (bytes: number) => {
    e.update({ cacheLimitBytes: bytes });
    setBusy("clear");
    try {
      await ipc.cacheSetLimit(bytes);
      await load();
      toast("success", "Cache limit applied", fmtBytes(bytes));
    } catch (err) {
      toast("error", "Cache limit not applied", errMsg(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <div className="grid grid-cols-2 gap-2 xl:grid-cols-4">
        <Stat label="Used" value={fmtBytes(stats?.usedBytes)} sub={stats ? `${stats.entries} entries` : undefined} />
        <Stat label="Pinned" value={fmtBytes(stats?.pinnedBytes)} />
        <Stat label="Unwritten" value={fmtBytes(stats?.dirtyBytes)} />
        <Stat label="Encryption" value={stats?.encrypted ? "On" : "Off"} />
      </div>
      <div>
        <div className="mb-2 flex items-center justify-between text-sm">
          <span className="font-medium">Cache limit</span>
          <span className="tnum text-muted">{fmtBytes(s.cacheLimitBytes)}</span>
        </div>
        <input type="range" min={0.25} max={50} step={0.25} value={gb} onChange={(ev) => e.update({ cacheLimitBytes: Math.round(Number(ev.target.value) * GB) })} className="w-full" aria-label="Cache limit in GiB" />
        <div className="mt-2 flex items-center gap-2">
          <Button size="sm" variant="primary" loading={busy === "clear"} onClick={() => void commitLimit(s.cacheLimitBytes)}>
            Apply limit
          </Button>
          <span className="text-xs text-muted">Minimum 64 MB. Apply evicts cached files above the new limit.</span>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => void doVerify()} loading={busy === "verify"}>
          Verify integrity
        </Button>
        <Button variant="danger" onClick={() => void clear()} disabled={busy !== null}>
          Clear cache
        </Button>
      </div>
      {verify && (
        <p className={`rounded-lg border px-3 py-2 text-xs ${verify.ok ? "border-success/30 bg-success/10 text-success" : "border-danger/30 bg-danger/10 text-danger"}`} role="status">
          {verify.ok ? "All cached files match their checksums." : `${verify.corrupt.length} corrupt cache entries (ids: ${verify.corrupt.slice(0, 8).join(", ")}${verify.corrupt.length > 8 ? "…" : ""}). Clear the cache and download again.`}
        </p>
      )}
      {dialog}
    </>
  );
}

// -------------------------------------------------------------- transfers

const limitOptions = [
  { v: "", label: "Unlimited" },
  { v: String(512 * 1024), label: "512 KB/s" },
  { v: String(1024 * 1024), label: "1 MB/s" },
  { v: String(5 * 1024 * 1024), label: "5 MB/s" },
  { v: String(10 * 1024 * 1024), label: "10 MB/s" },
  { v: String(50 * 1024 * 1024), label: "50 MB/s" },
];

function limitValue(bps: number | null): string {
  if (bps === null) return "";
  const known = limitOptions.find((o) => o.v === String(bps));
  return known ? known.v : String(bps);
}

export function TransfersSection() {
  const e = useSettingsEditor();
  const s = e.draft;
  return (
    <>
      <SettingRow title="Concurrent transfers" description="Files uploaded or downloaded at the same time.">
        <NumberField ariaLabel="Concurrent transfers" value={s.maxConcurrent} min={1} max={16} onChange={(v) => e.update({ maxConcurrent: v })} />
      </SettingRow>
      <SettingRow title="Upload limit">
        <Select value={limitValue(s.uploadLimitBps)} onChange={(ev) => e.update({ uploadLimitBps: ev.target.value === "" ? null : Number(ev.target.value) })}>
          {limitOptions.map((o) => (
            <option key={o.v} value={o.v}>
              {o.label}
            </option>
          ))}
        </Select>
      </SettingRow>
      <SettingRow title="Download limit">
        <Select value={limitValue(s.downloadLimitBps)} onChange={(ev) => e.update({ downloadLimitBps: ev.target.value === "" ? null : Number(ev.target.value) })}>
          {limitOptions.map((o) => (
            <option key={o.v} value={o.v}>
              {o.label}
            </option>
          ))}
        </Select>
      </SettingRow>
      <ToggleRow title="Allow metered networks" description="Transfer over connections marked as metered or hotspots." checked={s.meteredNetworkAllowed} onChange={(v) => e.update({ meteredNetworkAllowed: v })} />
      <ToggleRow title="Pause on battery" description="Hold transfers while the device runs on battery." checked={s.pauseOnBattery} onChange={(v) => e.update({ pauseOnBattery: v })} />
    </>
  );
}

export function NotificationsSection() {
  const e = useSettingsEditor();
  const s = e.draft;
  return (
    <>
      <ToggleRow title="System notifications" description="Show OS notifications from RustiDrive." checked={s.showNotifications} onChange={(v) => e.update({ showNotifications: v })} />
      <ToggleRow title="Notify when transfers finish" description="Notify after each completed upload or download." checked={s.notifyOnComplete} onChange={(v) => e.update({ notifyOnComplete: v })} />
    </>
  );
}

export function PrivacySection() {
  const e = useSettingsEditor();
  const s = e.draft;
  return (
    <>
      <ToggleRow title="Privacy mode" description="Masks file and folder names in lists and details." checked={s.privacyMode} onChange={(v) => e.update({ privacyMode: v })} />
      <ToggleRow title="Restrict previews" description="Disable image thumbnails." checked={s.restrictPreviews} onChange={(v) => e.update({ restrictPreviews: v })} />
      <SettingRow title="Auto-lock (timer-based)" description="The vault locks after this idle time. System sleep detection is not reliable, so a timer is used.">
        <Select value={String(s.autoLockSecs ?? "null")} onChange={(ev) => e.update({ autoLockSecs: ev.target.value === "null" ? null : Number(ev.target.value) })}>
          {AUTO_LOCK_OPTIONS.map((o) => (
            <option key={o.label} value={String(o.value ?? "null")}>
              {o.label}
            </option>
          ))}
        </Select>
      </SettingRow>
      <ToggleRow title="Lock when the system sleeps" description="Not available in this build yet." checked={false} onChange={() => undefined} disabled />
      <ToggleRow title="Protect names" description="Not available in this build yet." checked={false} onChange={() => undefined} disabled />
    </>
  );
}

export function UpdatesSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const s = e.draft;
  return (
    <>
      <ValueRow title="Current version" value={d.info ? `v${d.info.version}` : "—"} />
      <ToggleRow title="Check for updates" description="Look for a newer release when RustiDrive starts." checked={s.checkUpdates} onChange={(v) => e.update({ checkUpdates: v })} />
      <SettingRow
        title="Check now"
        description={
          d.updateError
            ? `The last check failed: ${d.updateError}`
            : d.update
              ? d.update.update
                ? `Version ${d.update.update.version} is available.`
                : "You are on the latest release."
              : "Contact GitHub for the latest release."
        }
      >
        <Button loading={d.checkingUpdate} onClick={() => void d.checkUpdate()}>
          Check for updates
        </Button>
      </SettingRow>
      {d.update?.update && (
        <div className="space-y-2 rounded-xl border border-border bg-panel-2/60 p-3">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium">RustiDrive {d.update.update.version}</span>
            <div className="flex gap-2">
              <Button
                size="sm"
                onClick={() => void d.patchSettings({ skippedUpdateVersion: d.update?.update?.version ?? null })}
                title="Hide this version until the next release"
              >
                Skip this version
              </Button>
            </div>
          </div>
          <p className="whitespace-pre-wrap text-xs text-muted">{d.update.update.notes || "No release notes."}</p>
          <div className="flex items-center gap-2 text-xs text-muted">
            <span>{fmtBytes(d.update.update.assetSize)}</span>
            <span className="truncate font-mono" title={d.update.update.releaseUrl}>
              {d.update.update.releaseUrl}
            </span>
            <Button size="sm" onClick={() => void copyText(d.update?.update?.releaseUrl ?? "").then((ok) => toast(ok ? "success" : "error", ok ? "Link copied" : "Copy failed"))}>
              Copy link
            </Button>
          </div>
        </div>
      )}
    </>
  );
}

export function AdvancedSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const [exported, setExported] = useState<string | null>(null);
  const [json, setJson] = useState("");
  const [issues, setIssues] = useState<string[] | null>(null);
  const { dialog, confirm } = useConfirm();

  const doExport = async () => {
    try {
      setExported(await ipc.settingsExport());
      setIssues(null);
    } catch (err) {
      toast("error", "Export failed", errMsg(err));
    }
  };

  const doImport = async () => {
    const ok = await confirm({ title: "Import these settings?", message: "The pasted JSON replaces every setting. Invalid values are reported and nothing is saved.", confirmLabel: "Import", tone: "primary" });
    if (!ok) return;
    try {
      const result = await ipc.settingsImport(json);
      setIssues(result);
      if (result.length === 0) {
        await d.reloadSettings();
        e.reset();
        toast("success", "Settings imported");
      }
    } catch (err) {
      setIssues([errMsg(err)]);
    }
  };

  return (
    <>
      <div>
        <div className="mb-2 flex items-center justify-between gap-3">
          <div>
            <div className="text-sm font-medium">Export settings</div>
            <div className="text-xs text-muted">No file access is requested: the JSON is shown here for you to copy.</div>
          </div>
          <Button onClick={() => void doExport()}>
            Generate JSON
          </Button>
        </div>
        {exported !== null && (
          <div className="space-y-2">
            <Textarea readOnly value={exported} rows={8} aria-label="Exported settings JSON" />
            <Button size="sm" onClick={() => void copyText(exported ?? "").then((ok) => toast(ok ? "success" : "error", ok ? "Settings copied" : "Copy failed"))}>
              Copy to clipboard
            </Button>
          </div>
        )}
      </div>
      <Field label="Import settings" error={issues && issues.length > 0 ? issues.join("; ") : undefined}>
        <Textarea value={json} onChange={(ev) => setJson(ev.target.value)} rows={8} placeholder='{ "theme": "dark", ... }' aria-label="Settings JSON to import" />
      </Field>
      <Button variant="primary" disabled={json.trim().length === 0} onClick={() => void doImport()}>
        Import
      </Button>
      {dialog}
    </>
  );
}

export function AboutSection() {
  const d = useAppData();
  return (
    <>
      <dl className="grid grid-cols-[120px_minmax(0,1fr)] gap-y-2 text-sm">
        <dt className="text-muted">Version</dt>
        <dd>{d.info ? d.info.version : "—"}</dd>
        <dt className="text-muted">Platform</dt>
        <dd>
          {d.info ? `${d.info.os} · ${d.info.arch}` : "—"}
        </dd>
        <dt className="text-muted">Provider</dt>
        <dd>{d.info?.provider ?? "—"}</dd>
        <dt className="text-muted">Device ID</dt>
        <dd className="font-mono text-xs break-all">{d.info?.deviceId ?? "—"}</dd>
      </dl>
      <div className="text-xs leading-relaxed text-muted">
        <p>
          Built with Tauri 2, React 18, TypeScript and Tailwind CSS. Icons by Lucide (ISC license). Tauri, React and Tailwind CSS are released under the MIT license.
        </p>
      </div>
    </>
  );
}


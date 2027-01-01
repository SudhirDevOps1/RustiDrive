import { useEffect, useState } from "react";
import { Monitor, Moon, Sun } from "lucide-react";
import { useAppData } from "../../hooks/useAppData";
import { toast } from "../../hooks/useToast";
import { ipc } from "../../lib/ipc";
import { errMsg } from "../../lib/utils";
import { Button } from "../Button";
import { NumberField, PasswordInput } from "../Input";
import { SettingRow, ToggleRow, useSettingsEditor } from "./common";

export function GeneralSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const s = e.draft;
  const [autostartBusy, setAutostartBusy] = useState(false);
  const isWindows = (d.info?.os ?? "").toLowerCase().includes("windows");

  const setAutostart = async (enabled: boolean) => {
    setAutostartBusy(true);
    try {
      const active = await ipc.autostartSet(enabled, s.startMinimized);
      if (active !== enabled) toast("warning", "Autostart was not changed", `The OS reports it is ${active ? "enabled" : "disabled"}.`);
      else toast("success", enabled ? "RustiDrive will start with your computer" : "Autostart disabled");
    } catch (err) {
      toast("error", "Could not change autostart", errMsg(err));
    } finally {
      setAutostartBusy(false);
    }
  };

  return (
    <>
      <SettingRow title="Language" description="Interface language code (for example en, hi, de).">
        <input className="input-base w-24" value={s.language} onChange={(ev) => e.update({ language: ev.target.value })} aria-label="Language" />
      </SettingRow>
      <AutostartRow isWindows={isWindows} busy={autostartBusy} onChange={setAutostart} />
      <ToggleRow title="Start minimized" description="Launch into the tray instead of showing the window." checked={s.startMinimized} onChange={(v) => e.update({ startMinimized: v })} />
      <ToggleRow title="Close to tray" description="Closing the window keeps RustiDrive running in the tray." checked={s.closeToTray} onChange={(v) => e.update({ closeToTray: v })} />
    </>
  );
}

/** Autostart is applied immediately (autostart_set); the OS answer after the call is shown as the state. */
function AutostartRow({ isWindows, busy, onChange }: { isWindows: boolean; busy: boolean; onChange: (v: boolean) => Promise<void> }) {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const run = async (v: boolean) => {
    await onChange(v);
    setEnabled(v);
  };
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{isWindows ? "Start with Windows" : "Start at login"}</div>
        <div className="mt-0.5 text-xs text-muted">
          {enabled === null ? "Applies immediately through the operating system." : enabled ? "Enabled. RustiDrive starts with the current minimized preference." : "Disabled."}
        </div>
      </div>
      <div className="flex gap-2">
        <Button size="sm" variant={enabled === true ? "primary" : "secondary"} loading={busy} onClick={() => void run(true)}>
          Enable
        </Button>
        <Button size="sm" disabled={enabled !== true || busy} onClick={() => void run(false)}>
          Disable
        </Button>
      </div>
    </div>
  );
}

export function AppearanceSection() {
  const e = useSettingsEditor();
  const s = e.draft;
  const modes = [
    { id: "dark", label: "Dark", icon: Moon },
    { id: "light", label: "Light", icon: Sun },
    { id: "system", label: "System", icon: Monitor },
  ];
  return (
    <>
      <SettingRow title="Theme" description="Dark is the default. System follows your operating system." stack>
        <div className="grid grid-cols-3 gap-2">
          {modes.map((m) => {
            const Icon = m.icon;
            const active = s.theme === m.id;
            return (
              <button
                key={m.id}
                type="button"
                aria-pressed={active}
                onClick={() => e.update({ theme: m.id })}
                className={`flex flex-col items-center gap-1.5 rounded-xl border p-3 text-sm transition ${active ? "border-accent-b bg-accent/15 text-accent" : "border-border text-muted hover:border-muted hover:text-text"}`}
              >
                <Icon size={18} />
                {m.label}
              </button>
            );
          })}
        </div>
      </SettingRow>
      <ToggleRow title="Privacy mode" description="Hides file and folder names in lists and previews." checked={s.privacyMode} onChange={(v) => e.update({ privacyMode: v })} />
      <ToggleRow title="Restrict previews" description="Never generate image thumbnails." checked={s.restrictPreviews} onChange={(v) => e.update({ restrictPreviews: v })} />
    </>
  );
}

export function StorageSection() {
  const e = useSettingsEditor();
  const d = useAppData();
  const s = e.draft;
  const [apiId, setApiId] = useState("");
  const [apiHash, setApiHash] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (apiId === "" && (d.settings?.apiId ?? null) !== null) setApiId(String(d.settings?.apiId ?? ""));
  }, [d.settings?.apiId]);

  const saveApiId = async () => {
    const n = Number(apiId);
    const hash = apiHash.trim();
    if (!Number.isInteger(n) || n <= 0) {
      toast("error", "Invalid API ID", "Enter the numeric API ID from my.telegram.org.");
      return;
    }
    if (!/^[0-9a-fA-F]{32}$/.test(hash)) {
      toast("error", "Invalid API hash", "The API hash is the 32-character hexadecimal string shown next to your API ID on my.telegram.org.");
      return;
    }
    setBusy(true);
    try {
      await ipc.accountSetApiId(n, hash);
      setApiHash("");
      await Promise.all([d.reloadSettings(), d.reloadAccount()]);
      toast("success", "API credentials saved", "Validated with Telegram. The hash is stored on this device only.");
    } catch (err) {
      toast("error", "API credentials not saved", errMsg(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium">Storage provider</div>
          <div className="text-xs text-muted">Files are stored in your private Telegram channel.</div>
        </div>
        <span className="rounded-full border border-border bg-panel-2 px-2.5 py-0.5 text-xs text-muted">{d.storage?.provider ?? d.account?.provider ?? "local"}</span>
      </div>
      <SettingRow
        title="Telegram API credentials"
        description="Create an application at my.telegram.org and copy its App api_id and App api_hash. The hash is stored locally only and is never shown again."
        stack
      >
        <div className="grid gap-2 sm:grid-cols-[10rem_minmax(0,1fr)_auto]">
          <input className="input-base" inputMode="numeric" value={apiId} onChange={(ev) => setApiId(ev.target.value)} placeholder="api_id (e.g. 1234567)" aria-label="Telegram API ID" autoComplete="off" />
          <PasswordInput value={apiHash} onChange={(ev) => setApiHash(ev.target.value)} placeholder="api_hash (32 hex characters)" aria-label="Telegram API hash" autoComplete="off" />
          <Button variant="primary" loading={busy} onClick={() => void saveApiId()}>
            Validate and save
          </Button>
        </div>
        <p className="text-xs text-muted">
          {d.settings?.apiId !== null ? `API ID ${d.settings?.apiId} is saved. ` : "No API ID saved yet. "}
          The API hash cannot be displayed after saving.
        </p>
      </SettingRow>
      <SettingRow title="Channel title" description="Name of the private channel used as the drive.">
        <input className="input-base w-56" value={s.channelTitle} onChange={(ev) => e.update({ channelTitle: ev.target.value })} aria-label="Channel title" />
      </SettingRow>
      <SettingRow title={`Part size${d.storage ? ` (provider limit ${Math.round(d.storage.partLimitBytes / 1024 / 1024)} MiB)` : ""}`} description="Large files are split into parts of this size.">
        <NumberField ariaLabel="Part size" value={s.partSizeMib} min={1} max={2000} step={1} unit="MiB" onChange={(v) => e.update({ partSizeMib: v })} />
      </SettingRow>
      <ToggleRow title="Encrypted cache" description="Encrypt files cached on this disk. Requires a vault." checked={s.encryptedCache} onChange={(v) => e.update({ encryptedCache: v })} />
    </>
  );
}


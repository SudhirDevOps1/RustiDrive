import { useState } from "react";
import { CheckCircle2, ClipboardCopy, Info, RefreshCw, XCircle } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useAsync } from "../hooks/useAsync";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { copyText, errMsg, goToSettings } from "../lib/utils";
import { relTime } from "../lib/format";
import type { MountHealth } from "../lib/types";
import { Badge, Card, KeyValue, PageHeader, SectionLabel, Skeleton } from "../components/Card";
import { Button } from "../components/Button";
import { Textarea } from "../components/Input";

/** App info, mount health, diagnostics report (with copy), vault/session guidance and troubleshooting. */
export function DiagnosticsPage() {
  const d = useAppData();
  const [report, setReport] = useState<string | null>(null);
  const [busy, setBusy] = useState<"report" | "health" | null>(null);
  const [health, setHealth] = useState<MountHealth | null>(null);
  const sessions = useAsync(() => ipc.accountSessions(), []);

  const buildReport = async () => {
    setBusy("report");
    try {
      setReport(await ipc.diagReport());
    } catch (e) {
      toast("error", "Report failed", errMsg(e));
    } finally {
      setBusy(null);
    }
  };

  const checkHealth = async () => {
    setBusy("health");
    try {
      setHealth(await ipc.mountHealth());
    } catch (e) {
      toast("error", "Health check failed", errMsg(e));
    } finally {
      setBusy(null);
    }
  };

  const refreshAll = async () => {
    await Promise.all([d.reloadSettings(), d.reloadVault(), d.reloadSync(), d.reloadMount(), d.reloadAccount()]);
    toast("success", "Refreshed");
  };

  const info = d.info;
  const os = (info?.os ?? "").toLowerCase();
  const isWindows = os.includes("windows");
  const isMac = os.includes("mac");

  return (
    <div className="h-full space-y-4 overflow-y-auto pr-1">
      <PageHeader
        title="Help & Diagnostics"
        description="Version details, virtual drive health and a report you can share when asking for support."
        actions={
          <>
            <Button icon={<RefreshCw size={16} />} onClick={() => void refreshAll()}>
              Refresh
            </Button>
            <Button variant="primary" icon={<ClipboardCopy size={16} />} onClick={() => void buildReport()} loading={busy === "report"}>
              {report === null ? "Generate report" : "Regenerate report"}
            </Button>
          </>
        }
      />

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card className="p-5">
          <SectionLabel className="mb-3">Application</SectionLabel>
          {info ? (
            <KeyValue
              items={[
                { label: "Version", value: info.version },
                { label: "Platform", value: `${info.os} · ${info.arch}` },
                { label: "Provider", value: info.provider },
                { label: "Device ID", value: <span className="font-mono text-xs break-all">{info.deviceId}</span> },
                { label: "Signed in", value: d.account?.state === "ready" ? `as ${d.account.user?.name ?? "Telegram user"}` : "No (local-only mode)" },
                { label: "Vault", value: d.vault ? (d.vault.created ? (d.vault.unlocked ? "Created, unlocked" : "Created, locked") : "Not created") : "—" },
              ]}
            />
          ) : (
            <Skeleton className="h-28 w-full" />
          )}
        </Card>

        <Card className="p-5">
          <div className="mb-3 flex items-center justify-between">
            <SectionLabel>Virtual drive</SectionLabel>
            <Button size="sm" onClick={() => void checkHealth()} loading={busy === "health"}>
              Check health
            </Button>
          </div>
          <KeyValue
            items={[
              { label: "Status", value: d.mount ? (d.mount.mounted ? `Mounted at ${d.mount.mountPoint}` : "Not mounted") : "—" },
              { label: "Backend", value: d.mount?.backend ?? "—" },
              {
                label: "Error",
                value: d.mount?.error ? <span className="text-danger">{d.mount.error}</span> : <span className="text-muted">None</span>,
              },
              {
                label: "WinFsp",
                value: health ? <Health ok={health.winfspFound} yes="Found" no="Not found" /> : <span className="text-muted">Not checked</span>,
              },
              {
                label: "FUSE",
                value: health ? <Health ok={health.fuseAvailable} yes="Available" no="Unavailable" /> : <span className="text-muted">Not checked</span>,
              },
            ]}
          />
          {health && <p className="mt-3 text-xs text-muted">{health.detail}</p>}
          <Button size="sm" variant="ghost" className="mt-3" onClick={() => goToSettings("virtual-drive")}>
            Virtual drive settings
          </Button>
        </Card>

        <Card className="p-5">
          <SectionLabel className="mb-3">Vault and sessions</SectionLabel>
          <ul className="space-y-2 text-sm text-muted">
            <li>The vault password encrypts cached files. It cannot be recovered; create the vault with a password you will remember.</li>
            <li>
              When the vault is locked, a full-screen prompt asks for the password. Drive actions are blocked until it is unlocked.
            </li>
            <li>
              Telegram sessions are listed under Settings → Telegram account. Use "Terminate all other sessions" to sign out everywhere else.
            </li>
            {sessions.data?.sessions && (
              <li>
                {sessions.data.sessions.length} Telegram session{sessions.data.sessions.length === 1 ? "" : "s"} active, last created {sessions.data.sessions.length > 0 ? relTime(Math.max(...sessions.data.sessions.map((x) => x.created))) : "—"}.
              </li>
            )}
          </ul>
        </Card>

        <Card className="p-5">
          <SectionLabel className="mb-3">Platform setup</SectionLabel>
          <ul className="space-y-3 text-sm">
            <SetupStep current={isWindows} title="Windows" body="Install WinFsp so the drive can appear as a letter. Download it from https://winfsp.dev/rel/ and restart RustiDrive afterwards." />
            <SetupStep current={!isWindows && !isMac} title="Linux" body="Install FUSE 3 (for example apt install fuse3 or dnf install fuse3) and make sure your user can access /dev/fuse." />
            <SetupStep current={isMac} title="macOS" body="Install macFUSE from https://osxfuse.github.io/ and allow the system extension when prompted." />
          </ul>
        </Card>
      </div>

      <Card className="p-5">
        <div className="mb-3 flex items-center justify-between gap-2">
          <SectionLabel>Diagnostic report</SectionLabel>
          <Button size="sm" icon={<ClipboardCopy size={14} />} disabled={report === null} onClick={() => void copyText(report ?? "").then((ok) => toast(ok ? "success" : "error", ok ? "Report copied" : "Copy failed"))}>
            Copy report
          </Button>
        </div>
        {report === null ? (
          <p className="text-sm text-muted">The report is generated on demand from the local index, store and logs. Sensitive values are redacted by the backend.</p>
        ) : (
          <Textarea readOnly value={report} rows={14} aria-label="Diagnostic report" />
        )}
      </Card>

      <Card className="p-5">
        <SectionLabel className="mb-3">Troubleshooting</SectionLabel>
        <ol className="list-decimal space-y-2 pl-5 text-sm text-muted">
          <li>Sign in to Telegram and confirm the API ID is set under Settings → Storage.</li>
          <li>Run Sync now on the Sync page; pending changes should drop to zero.</li>
          <li>If the virtual drive does not appear, check the health card above and install WinFsp or FUSE for your platform.</li>
          <li>For failed transfers, open Transfers → Failed to read the reason, then retry.</li>
          <li>Still stuck? Generate and copy the diagnostic report and open an issue on the project repository.</li>
        </ol>
      </Card>
    </div>
  );
}

function Health({ ok, yes, no }: { ok: boolean; yes: string; no: string }) {
  return ok ? (
    <Badge tone="success">
      <CheckCircle2 size={12} /> {yes}
    </Badge>
  ) : (
    <Badge tone={no === "Not found" ? "warning" : "danger"}>
      <XCircle size={12} /> {no}
    </Badge>
  );
}

function SetupStep({ current, title, body }: { current: boolean; title: string; body: string }) {
  return (
    <li className="rounded-lg border border-border bg-panel-2/40 p-3">
      <div className="mb-1 flex items-center gap-2">
        <span className="font-medium text-text">{title}</span>
        {current && (
          <Badge tone="accent">
            <Info size={12} /> Current platform
          </Badge>
        )}
      </div>
      <p className="text-xs leading-relaxed text-muted">{body}</p>
    </li>
  );
}


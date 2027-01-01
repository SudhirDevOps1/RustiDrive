import { useEffect, useState, type FormEvent } from "react";
import { Copy, LogOut, RefreshCw, ShieldCheck, Smartphone, X } from "lucide-react";
import { useAppData } from "../../hooks/useAppData";
import { useAsync } from "../../hooks/useAsync";
import { useEvent } from "../../hooks/useEvent";
import { toast } from "../../hooks/useToast";
import { ipc } from "../../lib/ipc";
import { copyText, errMsg } from "../../lib/utils";
import { fmtDate } from "../../lib/format";
import type { SessionList } from "../../lib/types";
import { Badge, ErrorState, Skeleton } from "../Card";
import { Button, IconButton } from "../Button";
import { Field, Input, PasswordInput } from "../Input";
import { useConfirm } from "../Modal";

type Step = "phone" | "code" | "password" | "qr";

/** Telegram sign-in (phone + code + optional 2FA password, or QR link), sessions and logout. */
export function TelegramAccount() {
  const d = useAppData();
  const account = d.account;
  const [step, setStep] = useState<Step>("phone");
  const [phone, setPhone] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [qrActive, setQrActive] = useState(false);
  const { dialog, confirm } = useConfirm();

  const signedIn = account?.state === "ready" && !!account.user;

  const sessions = useAsync<SessionList>(() => (signedIn ? ipc.accountSessions() : Promise.resolve({ sessions: [], note: "" })), [signedIn]);

  useEvent<string>("account://status", (status) => {
    if (status === "ready") {
      setNotice("Signed in. Finishing setup…");
      setQrActive(false);
      void d.reloadAccount();
    }
  });
  useEvent<string>("account://error", (message) => {
    setError(message);
    setBusy(false);
    setQrActive(false);
  });
  const qrUrl = d.qrUrl;
  useEvent<string>("account://qr", () => setStep("qr"));

  useEffect(() => {
    if (signedIn) {
      setStep("phone");
      setCode("");
      setPassword("");
    }
  }, [signedIn]);

  // Leaving the page stops a pending QR login.
  useEffect(() => () => void ipc.accountQrStop().catch(() => undefined), []);

  const run = async (fn: () => Promise<string>) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      return await fn();
    } catch (e) {
      setError(errMsg(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  const sendCode = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = phone.trim();
    if (!/^\+?[0-9\s()-]{5,20}$/.test(trimmed)) {
      setError("Enter a phone number in international format, for example +15551234567.");
      return;
    }
    const result = await run(() => ipc.accountRequestCode(trimmed));
    if (result !== null) {
      setNotice(/code/i.test(result) ? result : "A login code was sent to your Telegram app.");
      setStep("code");
    }
  };

  const signIn = async (e: FormEvent) => {
    e.preventDefault();
    if (code.trim().length === 0) {
      setError("Enter the login code.");
      return;
    }
    const result = await run(() => ipc.accountSignIn(code.trim()));
    if (result === null) return;
    if (/password/i.test(result)) {
      setNotice("This account has two-step verification. Enter your cloud password.");
      setStep("password");
    } else {
      setNotice("Signed in.");
      void d.reloadAccount();
    }
  };

  const checkPassword = async (e: FormEvent) => {
    e.preventDefault();
    if (password.length === 0) {
      setError("Enter your cloud password.");
      return;
    }
    const result = await run(() => ipc.accountCheckPassword(password));
    if (result !== null) {
      setNotice("Signed in.");
      void d.reloadAccount();
    }
  };

  const startQr = async () => {
    setError(null);
    setQrActive(true);
    await run(() => ipc.accountQrStart().then(() => "waiting"));
  };

  const stopQr = async () => {
    await ipc.accountQrStop().catch(() => undefined);
    setQrActive(false);
  };

  const logout = async () => {
    const ok = await confirm({
      title: "Sign out of Telegram?",
      message: "The drive switches to local-only storage until you sign in again. Files already in the cache stay on this device.",
      confirmLabel: "Sign out",
    });
    if (!ok) return;
    try {
      await ipc.accountLogout();
      await Promise.all([d.reloadAccount(), d.reloadStorage(), d.reloadSync()]);
      toast("success", "Signed out", "RustiDrive is running in local-only mode.");
    } catch (e) {
      toast("error", "Sign out failed", errMsg(e));
    }
  };

  const revokeOthers = async () => {
    const ok = await confirm({
      title: "Terminate all other Telegram sessions?",
      message: "Every other Telegram session on this account is terminated, including other RustiDrive devices. This session stays active.",
      confirmLabel: "Terminate others",
    });
    if (!ok) return;
    try {
      await ipc.accountRevokeOtherSessions();
      toast("success", "Other sessions terminated");
      await sessions.reload();
    } catch (e) {
      toast("error", "Could not terminate sessions", errMsg(e));
    }
  };

  if (!account) {
    return (
      <div className="space-y-2" aria-busy="true">
        <Skeleton className="h-5 w-40" />
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-9 w-2/3" />
      </div>
    );
  }

  if (signedIn && account.user) {
    return (
      <div className="space-y-5">
        <div className="flex items-center gap-3">
          <div className="flex h-11 w-11 items-center justify-center rounded-full bg-gradient-to-br from-accent to-accent-b font-semibold text-white">
            {(account.user.name || account.user.username || "?").slice(0, 2).toUpperCase()}
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <span className="truncate font-medium">{account.user.name || "Telegram user"}</span>
              {account.premium && <Badge tone="accent">Premium</Badge>}
            </div>
            <div className="truncate text-xs text-muted">@{account.user.username ?? "no username"} · storage: {account.provider}</div>
          </div>
          <Button variant="danger" icon={<LogOut size={16} />} onClick={() => void logout()}>
            Sign out
          </Button>
        </div>

        <section>
          <h4 className="mb-2 text-xs font-semibold tracking-wider text-muted uppercase">Active Telegram sessions</h4>
          {sessions.loading && sessions.data === null ? (
            <Skeleton className="h-20 w-full" />
          ) : sessions.error ? (
            <ErrorState message={sessions.error} onRetry={() => void sessions.reload()} />
          ) : (
            <>
              <ul className="divide-y divide-border rounded-xl border border-border">
                {(sessions.data?.sessions ?? []).map((s) => (
                  <li key={s.hash} className="flex items-center gap-3 px-3 py-2 text-sm">
                    <Smartphone size={16} className="shrink-0 text-muted" />
                    <div className="min-w-0 flex-1">
                      <div className="truncate">
                        {s.appName || "Telegram"} · {s.deviceModel}
                        {s.isCurrent && (
                          <Badge tone="success" className="ml-2">
                            This session
                          </Badge>
                        )}
                      </div>
                      <div className="text-xs text-muted">Created {fmtDate(s.created)}</div>
                    </div>
                  </li>
                ))}
              </ul>
              {sessions.data?.note && <p className="mt-2 text-xs text-muted">{sessions.data.note}</p>}
              <Button className="mt-3" icon={<ShieldCheck size={16} />} onClick={() => void revokeOthers()} disabled={sessions.loading}>
                Terminate all other sessions
              </Button>
            </>
          )}
        </section>
        {dialog}
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <div className="flex gap-1 rounded-lg bg-panel-2 p-1">
        {(["phone", "qr"] as const).map((m) => (
          <button
            key={m}
            type="button"
            onClick={() => {
              if (qrActive) void stopQr();
              setStep(m);
            }}
            className={`flex-1 rounded-md py-1.5 text-sm font-medium transition ${step === "qr" ? "bg-panel text-text shadow-sm" : "text-muted hover:text-text"}`}
          >
            {m === "phone" ? "Phone number" : "QR link"}
          </button>
        ))}
      </div>

      {d.settings?.apiId === null && (
        <p className="rounded-lg border border-warning/30 bg-warning/10 px-3 py-2 text-xs text-warning">
          Set your Telegram API ID and API hash under Storage before signing in.
        </p>
      )}

      {step === "qr" ? (
        <div className="space-y-3">
          <p className="text-sm text-muted">
            Open Telegram on your phone, go to <span className="text-text">Settings → Devices → Link Desktop Device</span>, then scan or open the login link below.
          </p>
          <div className="rounded-xl border border-border bg-bg p-4">
            <div className="mb-2 text-xs font-medium text-muted">Login link {qrActive ? "· waiting for approval" : qrUrl ? "· expired or cancelled" : ""}</div>
            <div className="max-h-24 overflow-auto rounded-lg bg-panel-2 p-3 font-mono text-xs break-all text-text select-all">{qrUrl ?? "No link generated yet."}</div>
            <div className="mt-3 flex flex-wrap gap-2">
              {!qrActive ? (
                <Button variant="primary" icon={<RefreshCw size={16} />} onClick={() => void startQr()} loading={busy}>
                  {qrUrl ? "Generate a new link" : "Generate login link"}
                </Button>
              ) : (
                <Button icon={<X size={16} />} onClick={() => void stopQr()}>
                  Cancel
                </Button>
              )}
              <IconButton
                label="Copy login link"
                icon={<Copy size={16} />}
                disabled={!qrUrl}
                onClick={() => void copyText(qrUrl ?? "").then((ok) => toast(ok ? "success" : "error", ok ? "Link copied" : "Copy failed"))}
              />
            </div>
          </div>
        </div>
      ) : step === "phone" ? (
        <form onSubmit={sendCode} className="space-y-3">
          <Field label="Phone number" hint="International format. Telegram sends the login code to your app, not by SMS.">
            <Input autoFocus value={phone} onChange={(e) => setPhone(e.target.value)} placeholder="+15551234567" inputMode="tel" autoComplete="tel" />
          </Field>
          <Button type="submit" variant="primary" loading={busy}>
            Send code
          </Button>
        </form>
      ) : step === "code" ? (
        <form onSubmit={signIn} className="space-y-3">
          <Field label="Login code" hint={notice ?? undefined}>
            <Input autoFocus value={code} onChange={(e) => setCode(e.target.value)} placeholder="12345" inputMode="numeric" autoComplete="one-time-code" />
          </Field>
          <div className="flex gap-2">
            <Button type="submit" variant="primary" loading={busy}>
              Sign in
            </Button>
            <Button onClick={() => setStep("phone")}>Back</Button>
          </div>
        </form>
      ) : (
        <form onSubmit={checkPassword} className="space-y-3">
          <Field label="Cloud password (two-step verification)" hint={notice ?? undefined}>
            <PasswordInput autoFocus value={password} onChange={(e) => setPassword(e.target.value)} />
          </Field>
          <div className="flex gap-2">
            <Button type="submit" variant="primary" loading={busy}>
              Verify and sign in
            </Button>
            <Button onClick={() => setStep("code")}>Back</Button>
          </div>
        </form>
      )}

      {error && <p className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-xs text-danger" role="alert">{error}</p>}
      {notice && step === "phone" && <p className="text-xs text-muted">{notice}</p>}
      {dialog}
    </div>
  );
}

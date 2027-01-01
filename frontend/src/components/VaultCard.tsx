import { useState, type FormEvent } from "react";
import { KeyRound, LockKeyhole, ShieldCheck } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { errMsg } from "../lib/utils";
import { fmtDuration } from "../lib/format";
import { Badge, KeyValue, Skeleton } from "./Card";
import { Button } from "./Button";
import { Field, PasswordInput, Select } from "./Input";
import { Modal } from "./Modal";

/** Auto-lock choices in seconds (null = never). */
export const AUTO_LOCK_OPTIONS: Array<{ value: number | null; label: string }> = [
  { value: 60, label: "After 1 minute" },
  { value: 300, label: "After 5 minutes" },
  { value: 900, label: "After 15 minutes" },
  { value: 3600, label: "After 1 hour" },
  { value: null, label: "Never" },
];

export function VaultMark() {
  return (
    <div className="mx-auto mb-4 flex h-12 w-12 items-center justify-center rounded-xl bg-gradient-to-br from-accent to-accent-b text-white shadow-sm shadow-accent/30">
      <LockKeyhole size={22} />
    </div>
  );
}

export function passwordProblem(password: string, confirm: string): string | null {
  if (password.length < 8) return "Use at least 8 characters.";
  if (password !== confirm) return "The passwords do not match.";
  return null;
}

/** Security card: create, unlock, lock and change the vault password. Used on Home and in Settings. */
export function VaultCard() {
  const d = useAppData();
  const vault = d.vault;
  const [creating, setCreating] = useState(false);
  const [changing, setChanging] = useState(false);
  const [busy, setBusy] = useState(false);

  if (!vault) {
    return (
      <div className="space-y-3" aria-busy="true">
        <Skeleton className="h-4 w-24" />
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-9 w-2/3" />
      </div>
    );
  }

  const run = async (title: string, fn: () => Promise<unknown>, after?: () => void) => {
    setBusy(true);
    try {
      await fn();
      await d.reloadVault();
      await d.reloadSettings();
      toast("success", title);
      after?.();
      return true;
    } catch (e) {
      toast("error", "Vault operation failed", errMsg(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  if (!vault.created) {
    return creating ? (
      <CreateVaultForm
        busy={busy}
        onCancel={() => setCreating(false)}
        onCreate={(password, protectNames) => run("Vault created", () => ipc.vaultCreate(password, protectNames), () => setCreating(false))}
      />
    ) : (
      <div className="text-sm text-muted">
        <p>No vault exists yet. A vault encrypts cached files with a password only you know.</p>
        <Button className="mt-3" variant="primary" icon={<ShieldCheck size={16} />} onClick={() => setCreating(true)}>
          Create vault
        </Button>
      </div>
    );
  }

  const lock = () => run("Vault locked", () => ipc.vaultLock());
  const changeAutoLock = async (value: number | null) => {
    const issues = await d.patchSettings({ autoLockSecs: value });
    if (issues.length > 0) toast("error", "Auto-lock not saved", issues[0]);
  };

  return (
    <div className="space-y-4">
      <KeyValue
        items={[
          { label: "Status", value: vault.unlocked ? <Badge tone="success" dot>Unlocked</Badge> : <Badge tone="warning" dot>Locked</Badge> },
          { label: "Key", value: vault.keyId ? <span className="font-mono text-xs">{vault.keyId.slice(0, 16)}</span> : "—" },
          { label: "Names", value: vault.protectNames ? "Protected" : "Not protected" },
          { label: "Auto-lock", value: vault.autoLockSecs ? fmtDuration(vault.autoLockSecs) : "Never" },
        ]}
      />
      <div className="flex flex-wrap items-center gap-2">
        {vault.unlocked ? (
          <Button icon={<LockKeyhole size={16} />} onClick={() => void lock()} loading={busy}>
            Lock now
          </Button>
        ) : (
          <span className="text-xs text-muted">Locked. Use the unlock prompt to continue.</span>
        )}
        <Button icon={<KeyRound size={16} />} onClick={() => setChanging(true)} disabled={!vault.unlocked}>
          Change password
        </Button>
      </div>
      {d.settings && (
        <Field label="Lock automatically">
          <Select value={String(vault.autoLockSecs ?? "null")} onChange={(e) => void changeAutoLock(e.target.value === "null" ? null : Number(e.target.value))}>
            {AUTO_LOCK_OPTIONS.map((o) => (
              <option key={o.label} value={String(o.value ?? "null")}>
                {o.label}
              </option>
            ))}
          </Select>
        </Field>
      )}
      {changing && (
        <ChangePasswordForm
          busy={busy}
          onClose={() => setChanging(false)}
          onSubmit={(oldPw, newPw) => run("Vault password changed", () => ipc.vaultChangePassword(oldPw, newPw), () => setChanging(false))}
        />
      )}
    </div>
  );
}

function CreateVaultForm({ busy, onCancel, onCreate }: { busy: boolean; onCancel: () => void; onCreate: (password: string, protectNames: boolean) => Promise<boolean> }) {
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [protectNames, setProtect] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const problem = passwordProblem(password, confirm);
    if (problem) {
      setError(problem);
      return;
    }
    setError(null);
    const ok = await onCreate(password, protectNames);
    if (ok) {
      setPassword("");
      setConfirm("");
    }
  };

  return (
    <form onSubmit={submit} className="space-y-3">
      <p className="text-sm text-muted">Choose a strong password. It encrypts cached files and cannot be recovered if lost.</p>
      <Field label="Password" error={error ?? undefined}>
        <PasswordInput autoFocus value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" />
      </Field>
      <Field label="Confirm password">
        <PasswordInput value={confirm} onChange={(e) => setConfirm(e.target.value)} autoComplete="new-password" />
      </Field>
      <label className="flex cursor-pointer items-center gap-2 text-sm">
        <input type="checkbox" checked={protectNames} onChange={(e) => setProtect(e.target.checked)} className="accent-[#3b82f6]" />
        Protect file and folder names
      </label>
      <div className="flex justify-end gap-2">
        <Button type="button" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" loading={busy}>
          Create vault
        </Button>
      </div>
    </form>
  );
}

function ChangePasswordForm({ busy, onClose, onSubmit }: { busy: boolean; onClose: () => void; onSubmit: (oldPw: string, newPw: string) => Promise<boolean> }) {
  const [oldPw, setOld] = useState("");
  const [newPw, setNew] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const problem = oldPw.length === 0 ? "Enter the current password." : passwordProblem(newPw, confirm);
    if (problem) {
      setError(problem);
      return;
    }
    setError(null);
    const ok = await onSubmit(oldPw, newPw);
    if (ok) {
      setOld("");
      setNew("");
      setConfirm("");
    }
  };

  return (
    <Modal open onClose={onClose} title="Change vault password" width="sm">
      <form onSubmit={submit} className="space-y-3">
        <Field label="Current password" error={error ?? undefined}>
          <PasswordInput autoFocus value={oldPw} onChange={(e) => setOld(e.target.value)} />
        </Field>
        <Field label="New password">
          <PasswordInput value={newPw} onChange={(e) => setNew(e.target.value)} autoComplete="new-password" />
        </Field>
        <Field label="Confirm new password">
          <PasswordInput value={confirm} onChange={(e) => setConfirm(e.target.value)} autoComplete="new-password" />
        </Field>
        <div className="flex justify-end gap-2 pt-1">
          <Button type="button" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" loading={busy}>
            Change password
          </Button>
        </div>
      </form>
    </Modal>
  );
}

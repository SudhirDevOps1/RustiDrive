import { useState, type FormEvent } from "react";
import { ShieldCheck } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { toast } from "../hooks/useToast";
import { ipc } from "../lib/ipc";
import { errMsg } from "../lib/utils";
import { Button } from "./Button";
import { Field, PasswordInput } from "./Input";
import { VaultMark } from "./VaultCard";

/** Full-screen gate shown while a vault exists but is locked. Drive work resumes after vault_unlock. */
export function VaultOverlay() {
  const d = useAppData();
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  if (!d.locked) return null;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (password.length === 0) {
      setError("Enter your vault password.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await ipc.vaultUnlock(password);
      await d.reloadVault();
      setPassword("");
      toast("success", "Vault unlocked", "Your files are available again.");
    } catch (err) {
      setError(errMsg(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex animate-fade-in items-center justify-center bg-bg/85 p-6 backdrop-blur-md">
      <div className="w-full max-w-sm rounded-2xl border border-border bg-panel p-6 shadow-pop" role="dialog" aria-modal="true" aria-label="Unlock vault">
        <VaultMark />
        <h1 className="text-center text-lg font-semibold">Vault is locked</h1>
        <p className="mt-1 text-center text-sm text-muted">Your drive is protected. Enter the vault password to continue.</p>

        <form onSubmit={submit} className="mt-5 space-y-3">
          <Field label="Vault password" error={error ?? undefined}>
            <PasswordInput
              autoFocus
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                setError(null);
              }}
              placeholder="Vault password"
              aria-invalid={!!error}
            />
          </Field>
          <Button type="submit" variant="primary" className="w-full" loading={busy} icon={<ShieldCheck size={16} />}>
            Unlock
          </Button>
        </form>

        <p className="mt-4 text-center text-xs text-muted">The vault cannot be opened without its password; there is no recovery.</p>
      </div>
    </div>
  );
}

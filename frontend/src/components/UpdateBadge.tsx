import { useState, type ReactNode } from "react";
import { Download } from "lucide-react";
import { useAppData } from "../hooks/useAppData";
import { useEvent } from "../hooks/useEvent";
import { ipc } from "../lib/ipc";
import { errMsg } from "../lib/utils";
import { fmtBytes } from "../lib/format";
import type { UpdateState } from "../lib/types";
import { Button } from "./Button";
import { Modal, useConfirm } from "./Modal";
import { ProgressBar } from "./Card";

export interface UpdateInstaller {
  /** Asks for confirmation, then runs update_install. */
  install: () => Promise<void>;
  /** Confirmation and progress dialogs; render once per installer. */
  dialogs: ReactNode;
  busy: boolean;
}

/** Shared by the top-bar badge and Settings → Updates. Progress arrives over update://progress and update://state. */
export function useUpdateInstaller(): UpdateInstaller {
  const d = useAppData();
  const { dialog, confirm } = useConfirm();
  const [progress, setProgress] = useState<UpdateState | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEvent<number>("update://progress", (fraction) => setProgress((p) => (p ? { ...p, fraction } : p)));
  useEvent<UpdateState>("update://state", (state) => setProgress(state));

  const install = async () => {
    const update = d.update?.update;
    if (!update || progress) return;
    setError(null);
    const ok = await confirm({
      title: `Install RustiDrive ${update.version}?`,
      message: (
        <>
          The update ({fmtBytes(update.assetSize)}) is downloaded from GitHub and the installer starts automatically. RustiDrive closes during the
          upgrade and restarts afterwards. Mount and transfers are stopped safely first.
        </>
      ),
      confirmLabel: "Download and install",
      tone: "primary",
    });
    if (!ok) return;
    setProgress({ fraction: 0, state: "downloading", message: `Downloading ${update.assetName}…` });
    try {
      await ipc.updateInstall();
    } catch (e) {
      setError(errMsg(e));
    }
  };

  const failed = error !== null || progress?.state === "failed";
  const installing = progress?.state === "installing";
  const dialogs = (
    <>
      {dialog}
      <Modal open={progress !== null} onClose={() => (failed ? (setProgress(null), setError(null)) : undefined)} title={failed ? "Update failed" : installing ? "Installing update" : "Downloading update"} width="sm">
        <ProgressBar value={installing ? 100 : failed ? null : Math.round((progress?.fraction ?? 0) * 100)} tone={failed ? "danger" : "success"} />
        <p className="mt-3 text-sm text-muted">{error ?? progress?.message}</p>
        {(failed || installing) && (
          <div className="mt-4 flex justify-end">
            <Button onClick={() => { setProgress(null); setError(null); }}>{failed ? "Close" : "OK"}</Button>
          </div>
        )}
      </Modal>
    </>
  );

  return { install, dialogs, busy: progress !== null && !failed };
}

/** "Update available" pill for the top bar; renders nothing when up to date or skipped. */
export function UpdateBadge() {
  const d = useAppData();
  const { install, dialogs, busy } = useUpdateInstaller();
  const update = d.update?.update ?? null;
  const skipped = update !== null && d.settings?.skippedUpdateVersion === update.version;
  if (!update || skipped || d.settings?.checkUpdates === false) return <>{dialogs}</>;

  return (
    <>
      <Button size="sm" variant="primary" icon={<Download size={16} />} onClick={() => void install()} loading={busy} title="A newer version is available">
        Update available · v{update.version}
      </Button>
      {dialogs}
    </>
  );
}

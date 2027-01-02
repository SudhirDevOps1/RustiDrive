import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { useAsync } from "./useAsync";
import { useEvent } from "./useEvent";
import { toast } from "./useToast";
import { useTransferFeed, type TransferFeed } from "./useTransfers";
import { ipc } from "../lib/ipc";
import { notifySystem } from "../lib/notify";
import { baseName } from "../lib/format";
import { errMsg, navigate } from "../lib/utils";
import type {
  AccountStatus,
  AppInfo,
  AppSettings,
  MountStatus,
  StorageOverview,
  SyncStatus,
  UpdateCheck,
  VaultStatus,
} from "../lib/types";

export interface AppData {
  info: AppInfo | null;
  settings: AppSettings | null;
  reloadSettings: () => Promise<unknown>;
  /** Applies a partial settings update immediately; returns the validation issues (empty = saved). */
  patchSettings: (patch: Partial<AppSettings>) => Promise<string[]>;
  storage: StorageOverview | null;
  storageLoading: boolean;
  reloadStorage: () => Promise<unknown>;
  account: AccountStatus | null;
  reloadAccount: () => Promise<unknown>;
  vault: VaultStatus | null;
  reloadVault: () => Promise<unknown>;
  /** True when a vault exists but is locked; drive operations are blocked meanwhile. */
  locked: boolean;
  sync: SyncStatus | null;
  reloadSync: () => Promise<unknown>;
  mount: MountStatus | null;
  reloadMount: () => Promise<unknown>;
  update: UpdateCheck | null;
  /** Message of the last failed check, or null when the last check succeeded. */
  updateError: string | null;
  checkingUpdate: boolean;
  checkUpdate: () => Promise<UpdateCheck | null>;
  offline: boolean;
  /** Latest tg:// login URL emitted by the QR login flow. */
  qrUrl: string | null;
  /** Live transfer feed (items plus derived speeds). */
  feed: TransferFeed;
}

export const AppDataContext = createContext<AppData | null>(null);

export function useAppData(): AppData {
  const value = useContext(AppDataContext);
  if (!value) throw new Error("useAppData must be used inside <AppDataContext.Provider>");
  return value;
}

/** Everything the shell (sidebar, top bar, vault overlay) and pages share. */
export function useAppDataState(): AppData {
  const info = useAsync(ipc.appInfo, []);
  const settings = useAsync(ipc.settingsGet, []);
  const storage = useAsync(ipc.storageOverview, []);
  const account = useAsync(ipc.accountStatus, []);
  const vault = useAsync(ipc.vaultStatus, []);
  const sync = useAsync(ipc.syncStatus, []);
  const mount = useAsync(ipc.mountStatus, []);
  const feed = useTransferFeed();
  const [update, setUpdate] = useState<UpdateCheck | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [offline, setOffline] = useState(() => typeof navigator === "undefined" ? false : !navigator.onLine);
  const [qrUrl, setQrUrl] = useState<string | null>(null);

  /** Last automatic check failure, shown on the Updates settings page instead of a startup toast. */
  const [updateError, setUpdateError] = useState<string | null>(null);

  /** `silent` (automatic checks) never raises a toast: an offline machine must not look broken on launch. */
  const checkUpdate = useCallback(async (silent = false): Promise<UpdateCheck | null> => {
    setCheckingUpdate(true);
    try {
      const result = await ipc.updateCheck();
      setUpdate(result);
      setUpdateError(null);
      return result;
    } catch (e) {
      const message = errMsg(e);
      setUpdateError(message);
      if (!silent) toast("error", "Update check failed", message);
      return null;
    } finally {
      setCheckingUpdate(false);
    }
  }, []);

  // Automatic check on launch, only while the user has enabled it.
  const checkUpdates = settings.data?.checkUpdates;
  const hasInfo = info.data !== null;
  useEffect(() => {
    if (checkUpdates && hasInfo) void checkUpdate(true);
  }, [checkUpdates, hasInfo, checkUpdate]);

  const reloadSettings = settings.reload;
  const current = settings.data;
  const patchSettings = useCallback(
    async (patch: Partial<AppSettings>): Promise<string[]> => {
      if (!current) return ["Settings are not loaded yet"];
      let issues: string[];
      try {
        issues = await ipc.settingsSet({ ...current, ...patch });
      } catch (e) {
        return [errMsg(e)];
      }
      if (issues.length === 0) await reloadSettings();
      return issues;
    },
    [current, reloadSettings],
  );

  // Network state.
  useEffect(() => {
    const set = () => setOffline(!navigator.onLine);
    window.addEventListener("online", set);
    window.addEventListener("offline", set);
    return () => {
      window.removeEventListener("online", set);
      window.removeEventListener("offline", set);
    };
  }, []);

  // Theme: follow the saved mode, and the OS while in "system" mode.
  const theme = settings.data?.theme;
  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: light)");
    const apply = () => {
      const light = theme === "light" || (theme === "system" && !!mq?.matches);
      document.documentElement.dataset.theme = light ? "light" : "dark";
    };
    apply();
    mq?.addEventListener?.("change", apply);
    return () => mq?.removeEventListener?.("change", apply);
  }, [theme]);

  // Event-driven refreshes.
  const reloadAccount = account.reload;
  const reloadVault = vault.reload;
  const reloadSync = sync.reload;
  const reloadMount = mount.reload;
  const wasUnlocked = useRef(false);
  useEvent<unknown>("account://status", () => void reloadAccount());
  useEvent<unknown>("account://user", () => void reloadAccount());
  useEvent<string>("account://error", (message) => toast("error", "Telegram account", message));
  useEvent<string>("vault://status", (status) => {
    if (status === "locked" && wasUnlocked.current) {
      wasUnlocked.current = false;
      toast("info", "Vault locked", "Unlock it to continue working with your files.");
    }
    void reloadVault();
  });
  useEvent<string>("sync://status", () => void reloadSync());
  useEvent<string>("account://qr", (url) => setQrUrl(url));
  const unlockedNow = !!vault.data?.unlocked;
  useEffect(() => {
    if (unlockedNow) wasUnlocked.current = true;
  }, [unlockedNow]);

  // Storage usage changes as transfers finish.
  const doneCount = feed.doneCount;
  const reloadStorage = storage.reload;
  useEffect(() => {
    if (doneCount > 0) void reloadStorage();
  }, [doneCount, reloadStorage]);

  // Tell the user when a transfer finishes or fails; also raise a system
  // notification when the setting is on and the window is in the background.
  const prevStates = useRef(new Map<string, string>());
  const showNotifications = settings.data?.showNotifications;
  const notifyOnComplete = settings.data?.notifyOnComplete;
  useEffect(() => {
    const next = new Map<string, string>();
    for (const t of feed.items) {
      next.set(t.id, t.state);
      const before = prevStates.current.get(t.id);
      if (!before || before === t.state) continue;
      const name = baseName(t.path);
      const verb = t.kind === "upload" ? "Upload" : "Download";
      if (t.state === "done") {
        toast("success", `${verb} complete`, name, { label: "View transfers", run: () => navigate("transfers") });
        if (showNotifications && notifyOnComplete && document.hidden) void notifySystem(`${verb} complete`, name);
      } else if (t.state === "failed") {
        toast("error", `${verb} failed`, t.error ? `${name}: ${t.error}` : name);
        if (showNotifications && document.hidden) void notifySystem(`${verb} failed`, name);
      }
    }
    prevStates.current = next;
  }, [feed.items, showNotifications, notifyOnComplete]);

  return {
    info: info.data,
    settings: settings.data,
    reloadSettings,
    patchSettings,
    storage: storage.data,
    storageLoading: storage.loading,
    reloadStorage,
    account: account.data,
    reloadAccount,
    vault: vault.data,
    reloadVault,
    locked: !!vault.data?.created && !vault.data?.unlocked,
    sync: sync.data,
    reloadSync,
    mount: mount.data,
    reloadMount,
    update,
    checkingUpdate,
    checkUpdate,
    updateError,
    offline,
    qrUrl,
    feed,
  };
}

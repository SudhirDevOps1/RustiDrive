import { invoke } from "@tauri-apps/api/core";
import type {
  AccountStatus,
  AppInfo,
  AppSettings,
  CacheStats,
  CacheVerify,
  ChecksumResult,
  ConflictChoice,
  MountHealth,
  MountStatus,
  NodeDto,
  SearchFilters,
  SessionList,
  SpeedSample,
  StorageOverview,
  SyncReport,
  SyncStatus,
  TransferRecord,
  UpdateCheck,
  VaultStatus,
} from "./types";

/** Every command resolves to a plain value or rejects with a redacted string. */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    if (!args) return await invoke<T>(cmd);
    const clean: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(args)) if (v !== undefined) clean[k] = v;
    return await invoke<T>(cmd, clean);
  } catch (e) {
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
  }
}

export const ipc = {
  // Account
  accountStatus: () => call<AccountStatus>("account_status"),
  /** Validates the credentials with Telegram, then stores them. The hash is never returned to the UI. */
  accountSetApiId: (apiId: number, apiHash: string) => call<void>("account_set_api_id", { apiId, apiHash }),
  accountRequestCode: (phone: string) => call<string>("account_request_code", { phone }),
  accountSignIn: (code: string) => call<string>("account_sign_in", { code }),
  accountCheckPassword: (password: string) => call<string>("account_check_password", { password }),
  accountQrStart: () => call<void>("account_qr_start"),
  accountQrStop: () => call<void>("account_qr_stop"),
  accountLogout: () => call<void>("account_logout"),
  accountSessions: () => call<SessionList>("account_sessions"),
  accountRevokeOtherSessions: () => call<void>("account_revoke_other_sessions"),

  // Vault
  vaultStatus: () => call<VaultStatus>("vault_status"),
  vaultCreate: (password: string, protectNames: boolean) =>
    call<VaultStatus>("vault_create", { password, protectNames }),
  vaultUnlock: (password: string) => call<VaultStatus>("vault_unlock", { password }),
  vaultLock: () => call<VaultStatus>("vault_lock"),
  vaultChangePassword: (old: string, next: string) =>
    call<void>("vault_change_password", { old, new: next }),

  // Drive
  driveList: (path: string) => call<NodeDto[]>("drive_list", { path }),
  driveStat: (path: string) => call<NodeDto>("drive_stat", { path }),
  driveMkdir: (path: string) => call<NodeDto>("drive_mkdir", { path }),
  driveRename: (path: string, newName: string) => call<void>("drive_rename", { path, newName }),
  driveMove: (paths: string[], destDir: string) => call<void>("drive_move", { paths, destDir }),
  driveCopy: (paths: string[], destDir: string) => call<void>("drive_copy", { paths, destDir }),
  /** Returns the ids of the deleted nodes (used for Undo). */
  driveDelete: (paths: string[]) => call<number[]>("drive_delete", { paths }),
  driveRestore: (ids: number[]) => call<void>("drive_restore", { ids }),
  driveFavorite: (path: string, favorite: boolean) => call<void>("drive_favorite", { path, favorite }),
  drivePinOffline: (path: string, pinned: boolean) => call<void>("drive_pin_offline", { path, pinned }),
  driveSearch: (query: string, filters: SearchFilters) => call<NodeDto[]>("drive_search", { query, filters }),
  driveRecent: () => call<NodeDto[]>("drive_recent"),
  driveFavorites: () => call<NodeDto[]>("drive_favorites"),
  driveOffline: () => call<NodeDto[]>("drive_offline"),
  driveConflicts: () => call<NodeDto[]>("drive_conflicts"),
  driveResolveConflict: (path: string, keep: ConflictChoice) =>
    call<void>("drive_resolve_conflict", { path, keep }),
  driveCheckChecksum: (path: string) => call<ChecksumResult>("drive_check_checksum", { path }),
  driveDuplicates: () => call<NodeDto[][]>("drive_duplicates"),
  storageOverview: () => call<StorageOverview>("storage_overview"),

  // Transfers
  transfersList: () => call<TransferRecord[]>("transfers_list"),
  transferUpload: (paths: string[], destDir: string, recursive?: boolean) =>
    call<TransferRecord[]>("transfer_upload", { paths, destDir, recursive }),
  transferDownload: (path: string, dest: string) =>
    call<TransferRecord>("transfer_download", { path, dest }),
  transferPause: (id: string) => call<void>("transfer_pause", { id }),
  transferResume: (id: string) => call<void>("transfer_resume", { id }),
  transferCancel: (id: string) => call<void>("transfer_cancel", { id }),
  transferRetry: (id: string) => call<void>("transfer_retry", { id }),
  transferSetPriority: (id: string, priority: number) =>
    call<void>("transfer_set_priority", { id, priority }),
  transfersClearFinished: () => call<number>("transfers_clear_finished"),
  transfersSpeedHistory: () => call<SpeedSample[]>("transfers_speed_history"),

  // Cache
  cacheStats: () => call<CacheStats>("cache_stats"),
  cacheClear: () => call<number>("cache_clear"),
  cacheVerify: () => call<CacheVerify>("cache_verify"),
  cacheSetLimit: (bytes: number) => call<void>("cache_set_limit", { bytes }),

  // Sync
  syncStatus: () => call<SyncStatus>("sync_status"),
  syncNow: () => call<SyncReport>("sync_now"),
  syncRebuildIndex: () => call<SyncReport>("sync_rebuild_index"),
  devicesRemove: (id: string) => call<void>("devices_remove", { id }),

  // Mount
  mountStatus: () => call<MountStatus>("mount_status"),
  mountDrive: () => call<MountStatus>("mount_drive"),
  unmountDrive: () => call<void>("unmount_drive"),
  mountHealth: () => call<MountHealth>("mount_health"),

  // Settings
  settingsGet: () => call<AppSettings>("settings_get"),
  settingsSet: (settings: AppSettings) => call<string[]>("settings_set", { settings }),
  autostartSet: (enabled: boolean, minimized?: boolean) =>
    call<boolean>("autostart_set", { enabled, minimized }),
  settingsExport: () => call<string>("settings_export"),
  settingsImport: (json: string) => call<string[]>("settings_import", { json }),

  // Diagnostics
  diagReport: () => call<string>("diag_report"),
  appInfo: () => call<AppInfo>("app_info"),
  updateCheck: () => call<UpdateCheck>("update_check"),
  updateInstall: () => call<void>("update_install"),
  previewThumbnail: (path: string) => call<string | null>("preview_thumbnail", { path }),
};

export type Ipc = typeof ipc;

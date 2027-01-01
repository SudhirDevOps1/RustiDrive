// Typed mirror of the Rust IPC contract (serde camelCase JSON).

export type NodeKind = "file" | "folder";
export type NodeStatus = "synced" | "pending" | "uploading" | "conflict" | "unavailable";

export interface NodeDto {
  id: number;
  path: string;
  name: string;
  parent: string;
  kind: NodeKind | string;
  size: number;
  mtime: number;
  ctime: number;
  favorite: boolean;
  offline: boolean;
  cached: boolean;
  status: NodeStatus | string;
  version: number;
  modifiedBy: string;
  checksum: string | null;
}

export type TransferState = "queued" | "active" | "paused" | "failed" | "done" | "cancelled";

export interface TransferRecord {
  id: string;
  kind: "upload" | "download" | string;
  path: string;
  local: string;
  state: TransferState | string;
  bytesDone: number;
  total: number;
  error: string | null;
  createdAt: number;
  finishedAt: number | null;
  priority: number;
  attempts: number;
}

export type ThemeMode = "dark" | "light" | "system";

export interface AppSettings {
  theme: ThemeMode | string;
  startMinimized: boolean;
  closeToTray: boolean;
  showNotifications: boolean;
  language: string;
  autoMount: boolean;
  driveLetter: string;
  mountPoint: string;
  driveLabel: string;
  autoLockSecs: number | null;
  lockOnSleep: boolean;
  protectNames: boolean;
  encryptedCache: boolean;
  privacyMode: boolean;
  restrictPreviews: boolean;
  cacheLimitBytes: number;
  autoSync: boolean;
  syncIntervalSecs: number;
  maxConcurrent: number;
  uploadLimitBps: number | null;
  downloadLimitBps: number | null;
  meteredNetworkAllowed: boolean;
  pauseOnBattery: boolean;
  notifyOnComplete: boolean;
  apiId: number | null;
  channelTitle: string;
  partSizeMib: number;
  checkUpdates: boolean;
  skippedUpdateVersion: string | null;
}

export interface StorageOverview {
  usedBytes: number;
  fileCount: number;
  folderCount: number;
  provider: string;
  partLimitBytes: number;
  premium: boolean;
  note: string;
}

export interface CacheStats {
  usedBytes: number;
  maxBytes: number;
  entries: number;
  pinnedBytes: number;
  dirtyBytes: number;
  encrypted: boolean;
}

export interface Device {
  id: string;
  name: string;
  os: string;
  createdAt: number;
  lastSeen: number;
  removed: boolean;
  sessionHint: string;
}

export interface SyncStatus {
  lastSync: number | null;
  inProgress: boolean;
  pendingChanges: number;
  devices: Device[];
  revision: number | null;
  provider: string;
}

export interface MountStatus {
  mounted: boolean;
  mountPoint: string;
  backend: string;
  error: string | null;
}

export interface VaultStatus {
  created: boolean;
  unlocked: boolean;
  keyId: string | null;
  protectNames: boolean;
  autoLockSecs: number | null;
}

export interface UserInfo {
  id: number;
  name: string;
  username: string | null;
  premium: boolean;
}

export interface AccountStatus {
  state: "ready" | "logged_out" | string;
  phone: string | null;
  user: UserInfo | null;
  apiId: number | null;
  provider: string;
  channelTitle: string;
  premium: boolean;
}

export interface UpdateInfo {
  version: string;
  notes: string;
  assetName: string;
  assetUrl: string;
  assetSize: number;
  releaseUrl: string;
}

export interface UpdateCheck {
  currentVersion: string;
  update: UpdateInfo | null;
}

export interface UpdateState {
  fraction: number;
  state: string;
  message: string;
}

export interface ChecksumResult {
  ok: boolean;
  expected: string | null;
  actual: string;
}

export interface CacheVerify {
  ok: boolean;
  corrupt: number[];
}

/** One bucket of transfer byte counters (the backend reports daily totals). */
export interface SpeedSample {
  t: number;
  up: number;
  down: number;
}

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  provider: string;
  deviceId: string;
}

export interface MountHealth {
  winfspFound: boolean;
  fuseAvailable: boolean;
  detail: string;
}

export interface SessionInfo {
  hash: number;
  appName: string;
  deviceModel: string;
  created: number;
  isCurrent: boolean;
}

export interface SessionList {
  sessions: SessionInfo[];
  note: string;
}

export interface SyncReport {
  revision: number | null;
  applied: number;
  published: number;
  conflicts: number;
  deleted: number;
  remoteFound: number;
  startedAt: number;
  finishedAt: number;
}

export interface SearchFilters {
  kind: string | null;
  minSize: number | null;
  maxSize: number | null;
  modifiedAfter: number | null;
  modifiedBefore: number | null;
  extension: string | null;
  favoritesOnly: boolean;
  folder: string | null;
}

export type ConflictChoice = "local" | "remote" | "both";

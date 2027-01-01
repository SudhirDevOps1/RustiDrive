# Architecture

RustiDrive is a Cargo workspace of small crates plus a Tauri 2 shell. The shell
composes the crates and exposes them to the web UI as commands; all storage,
encryption, sync and filesystem logic lives in the crates and has no dependency
on Tauri.

## Workspace layout

| Crate | Depends on | Responsibility |
|---|---|---|
| `app-core` | external only | `RustDriveError`, `AppSettings`, `AppPaths`, logging with redaction, device id, SemVer helpers |
| `storage-engine` | app-core, encryption | `StorageProvider` trait, `StoredPart`, `ObjectManifest`, `ObjectStore` (split, encrypt, resume, ranged reads), `MemoryProvider`, `LocalProvider` |
| `telegram-provider` | app-core, storage-engine | `TelegramProvider` implementing `StorageProvider` over a private channel; login by phone code, QR and 2FA; flood waits |
| `filesystem` | metadata-store, storage-engine, transfer-engine, cache-engine, encryption | `VirtualFilesystem` trait, `DriveBackend`, `fuse` (fuser) and `winfs` (winfsp-rs) adapters |
| `encryption` | app-core | `MasterKey`, `Vault`, RDF1 chunk format, `EncryptingWriter` / `DecryptingReader`, encrypted names |
| `sync-engine` | metadata-store, storage-engine, encryption | Index snapshots, three-way merge, conflict copies, tombstones, device registry |
| `transfer-engine` | metadata-store, storage-engine, encryption | Bounded queue, `RateLimiter`, backoff, cancellation, history, `KeySource` |
| `cache-engine` | metadata-store, storage-engine, encryption | LRU cache, pinned offline files, dirty-entry protection, integrity checks, optional encryption |
| `metadata-store` | app-core, storage-engine | SQLite schema and migrations, `Node`, `MetadataRepository`, `SqliteRepository` |
| `thumbnail-engine` | app-core | Image thumbnails with decode limits |
| `platform` | app-core | Autostart, `--minimized`, open file, power state, mount point helpers |
| `diagnostics` | app-core, metadata-store, storage-engine | Redacted diagnostics report |
| `update-engine` | app-core | GitHub Releases check, trusted URL guard, download, installer launch |
| `src-tauri` | all of the above | Tauri commands (`commands.rs`), `AppState`, tray, mount, shutdown |
| `frontend` | none (talks to `src-tauri` over IPC only) | React 18 + TypeScript (strict) + Vite 6 + Tailwind web UI; presentation only |

## Dependency rules

1. `app-core` is the root. It depends on nothing in the workspace.
2. `encryption` depends only on `app-core`. It must never depend on storage,
   network or UI code.
3. `storage-engine` defines the `StorageProvider` abstraction. Providers
   (`telegram-provider`) depend on it, never the other way round.
4. Only `telegram-provider` imports `grammers`. No other crate knows Telegram
   exists; adding S3 or WebDAV later means adding a provider, not editing engines.
5. `metadata-store` owns the SQLite schema. Other crates read and write through
   the `MetadataRepository` trait and do not open the database themselves.
6. `filesystem` composes metadata, cache, transfers and storage behind the
   `VirtualFilesystem` trait. Platform adapters (`fuse`, `winfs`) implement only
   that trait.
7. `src-tauri` is the only crate allowed to know about all of the above. Keep
   logic out of it; put new behaviour in the crate that owns the concern.
8. `frontend` is presentation only. It holds no business logic, no crypto and
   no direct access to files, the database or Telegram. Every effect goes
   through a Tauri command in `frontend/src/lib/ipc.ts`.

## Frontend

The UI is a React 18 + TypeScript (`strict`) + Vite 6 + Tailwind CSS app. It
is laid out as pages (`frontend/src/pages`), reusable components
(`components/`, with the explorer pieces under `components/explorer` and the
settings sections under `components/settings`), hooks (`hooks/`) and plain
helpers (`lib/`). Notable pieces: `App.tsx` routing and top-level state, the
tray-driven `TopBar`, `UpdateBadge`, `VaultOverlay` (shown while the vault is
locked), `Toaster`, and SVG charts in `components/charts.tsx`.

Rules for the frontend:

- **IPC contract.** `lib/ipc.ts` is the single place that calls
  `invoke`. It wraps each Rust command in a typed function, drops `undefined`
  arguments and normalises rejections to `Error` with a redacted message.
  Components call `ipc.*`; they never call `invoke` themselves.
- **Secrets.** `api_hash` is sent once through `ipc.accountSetApiId` and the
  Rust side never returns it (`settings_get` and `settings_export` strip it).
  Passwords passed to `vault_create`, `vault_unlock` and
  `vault_change_password` are held in component state only for the duration
  of the call.
- **No new npm dependencies** without justification; the runtime dependencies
  are `@tauri-apps/api`, the dialog and notification plugins, and `lucide-react`.

The IPC surface mirrors the Tauri commands in `src-tauri/src/commands.rs`:

| Group | Commands |
|---|---|
| Account | `account_status`, `account_set_api_id`, `account_request_code`, `account_sign_in`, `account_check_password`, `account_qr_start`, `account_qr_stop`, `account_logout`, `account_sessions`, `account_revoke_other_sessions` |
| Vault | `vault_status`, `vault_create`, `vault_unlock`, `vault_lock`, `vault_change_password` |
| Drive | `drive_list`, `drive_stat`, `drive_mkdir`, `drive_rename`, `drive_move`, `drive_copy`, `drive_delete`, `drive_restore`, `drive_favorite`, `drive_pin_offline`, `drive_search`, `drive_recent`, `drive_favorites`, `drive_offline`, `drive_conflicts`, `drive_resolve_conflict`, `drive_check_checksum`, `drive_duplicates`, `storage_overview` |
| Transfers | `transfers_list`, `transfer_upload`, `transfer_download`, `transfer_pause`, `transfer_resume`, `transfer_cancel`, `transfer_retry`, `transfer_set_priority`, `transfers_clear_finished`, `transfers_speed_history` |
| Cache | `cache_stats`, `cache_clear`, `cache_verify`, `cache_set_limit` |
| Sync | `sync_status`, `sync_now`, `sync_rebuild_index`, `devices_remove` |
| Mount | `mount_status`, `mount_drive`, `unmount_drive`, `mount_health` |
| Settings | `settings_get`, `settings_set`, `autostart_set`, `settings_export`, `settings_import` |
| Diagnostics and updates | `diag_report`, `app_info`, `update_check`, `update_install`, `preview_thumbnail` |

(`build_sync_pub` in `commands.rs` is an internal helper and is not wrapped by
the frontend.) The frontend has no unit tests yet; CI type-checks it via
`npm run build` (`tsc && vite build`).

## Core traits

```rust
// crates/storage-engine/src/provider.rs
#[async_trait]
pub trait StorageProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn capabilities(&self) -> Result<Capabilities>;
    async fn put_blob(&self, data: &[u8], name: &str, tag: &str) -> Result<StoredPart>;
    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>>;
    async fn put_part_stream(&self, data: &mut (dyn AsyncRead + Unpin + Send), size: u64,
        name: &str, resume_state: Option<serde_json::Value>, progress: Option<PartProgress>)
        -> Result<(StoredPart, Option<serde_json::Value>)>;
    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>>;
    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()>;
    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>>;
    async fn health(&self) -> Result<HealthStatus>;
}

// crates/filesystem/src/lib.rs
#[async_trait]
pub trait VirtualFilesystem: Send + Sync {
    async fn entry(&self, path: &str) -> Result<EntryInfo>;
    async fn list_dir(&self, path: &str) -> Result<Vec<EntryInfo>>;
    async fn read_at(&self, path: &str, offset: u64, len: u64) -> Result<Vec<u8>>;
    async fn mkdir(&self, path: &str) -> Result<()>;
    async fn create_file(&self, path: &str) -> Result<()>;
    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<u32>;
    async fn release(&self, path: &str, written: bool) -> Result<()>;
    async fn rename(&self, from: &str, to: &str) -> Result<()>;
    async fn remove(&self, path: &str) -> Result<()>;
    async fn set_mtime(&self, path: &str, mtime_ms: i64) -> Result<()>;
}

// crates/metadata-store/src/repository.rs
#[async_trait]
pub trait MetadataRepository: Send + Sync {
    async fn resolve(&self, path: &str) -> Result<Option<Node>>;
    async fn children(&self, parent_id: i64) -> Result<Vec<Node>>;
    async fn insert_node(&self, node: &Node) -> Result<Node>;
    // ... move_node, set_deleted, add_version, replace_index, transfers, cache, devices
}
```

### Key source

Engines never hold the master key directly. `transfer-engine` defines:

```rust
pub type KeySource = Arc<dyn Fn() -> Option<MasterKey> + Send + Sync>;
```

`AppState` in `src-tauri` keeps one `Mutex<Option<MasterKey>>` slot and hands out
closures that clone the slot's current value. When the vault is locked, auto-locked
or the app is shutting down, the slot is set to `None` and every engine sees "no
key" on its next call. Nothing re-reads `vault.json` or re-derives the key
without the user entering the password.

## Data flows

### Upload

```
 app writes file / transfer_upload
        |
        v
 +-------------------+     +------------------+     +----------------------+
 | TransferEngine    |     | ObjectStore      |     | StorageProvider     |
 | queue, priority,  |-->  | split into parts |-->  | TelegramProvider     |
 | rate limit        |     | (default 1900MiB)|     | 512 KiB chunks,      |
 | retries/backoff   |     | EncryptingWriter |     | resume state         |
 +-------------------+     +------------------+     +----------------------+
        |                                                |
        | progress / speed / ETA                         | StoredPart (file_id, ...)
        v                                                v
 +---------------------+                           +--------------------+
 | metadata.db         | <------ ObjectManifest--- | private channel    |
 | transfers history   |         (part list +      | (document messages)|
 | node.manifest       |          checksums)       +--------------------+
 +---------------------+
```

With the vault unlocked, `ObjectStore` wraps the stream in `EncryptingWriter`
before splitting, so the provider only ever sees RDF1 ciphertext. If the upload
is interrupted, the provider's resume state (Telegram `file_id` plus the set of
confirmed 512 KiB parts) is persisted and `put_part_stream` continues from there.

### Download and ranged read

```
 read_at(path, offset, len)
        |
        v
 +---------------+   hit   +-------------+
 | DriveBackend  |-------->| CacheEngine |--> decrypt if encrypted cache --> plaintext
 +---------------+         +-------------+
        | miss
        v
 | Node.manifest -> map [offset,len) onto parts -> for each part:
 |     ObjectStore::read_range -> provider.get_range -> DecryptingReader (chunk-aligned)
 |     cache the fetched part (LRU, respects size limit)
 v
 plaintext bytes
```

Reads are chunk-aligned: a 4 KiB read in the middle of a 1 GiB file fetches only
the 1 MiB encrypted chunk(s) that cover it, within the 1900 MiB part that holds
them.

### Sync round

```
 every sync_interval_secs (default 900) or manual "Sync now"
        |
        v
 | 1. provider.find_latest_tagged("index") -> remote IndexSnapshot
 | 2. load local IndexSnapshot from metadata.db
 | 3. three-way merge (remote, local, last-published base):
 |      - remote-only change           -> applied locally
 |      - local-only change            -> kept; will be published
 |      - both changed, same signature -> no-op
 |      - both changed, different      -> keep local, add "<name> (conflict from <device> at <time>)"
 |      - remote delete, local clean   -> tombstone locally
 |      - remote delete, local edited  -> edit wins
 | 4. publish merged snapshot (encrypted when name protection is on)
 | 5. record devices seen
 v
 both devices converge on the next round
```

An entry's signature covers kind, size, deletion flag, mtime, part list,
checksum and encrypted name. It deliberately excludes favorites and offline
pins, which are per-device.

### Virtual-drive write-through

```
 create_file / open for write
        |
        v
 | DriveBackend creates a staging file: <cache>/staging/<node id>.tmp
 | (for an existing file, current content is fetched into it first)
        |
        v
 | write_at(...)  -- application writes go to the staging file (plaintext)
        |
        v
 | release(path, written=true)
        |     - transfers.insert_external(record{ local: staging, remote: path })
        |     - returns immediately; the application's close() does not wait
        v
 | TransferEngine uploads the staging file -> ObjectStore -> provider
        |     - on success: node.manifest = new ObjectManifest, staging removed,
        |       version recorded, index marked dirty for the next sync round
        |     - on failure: backoff and retry; the node keeps its previous manifest
        v
 next sync round publishes the new manifest to the remote index
```

Until the upload finishes, the node has no new manifest; a read of the file
returns the previously uploaded content (or the error "file is not uploaded
yet" for a brand-new file).

## Bounded concurrency and backpressure

- **Transfers.** `TransferEngine` runs at most `max_concurrent` transfers
  (default 3). Further items wait in the persisted queue. Upload and download
  bandwidth limits are enforced by a token-bucket `RateLimiter` that the
  provider stream wrappers consult before each read or write.
- **Retries.** Failures back off exponentially from 2 s, capped at 60 s.
  Telegram `FLOOD_WAIT_n` sleeps for `n + 1` seconds (capped at 180 s) instead
  of the exponential schedule.
- **Flood gate.** `telegram-provider` keeps one flood gate per client; every
  call takes a turn so concurrent tasks cannot each trigger their own wait.
- **Cache.** The LRU enforces `cache_limit_bytes` (default 2 GiB). Pinned
  (offline) and dirty entries are never evicted; if they alone exceed the
  limit the cache can grow past it and the UI reports that.
- **Thumbnails.** Decoding is refused above 8192 px per side or a 256 MiB
  allocation, and output is bounded to a 256 px edge by default.
- **Filesystem callbacks.** On Linux and macOS each FUSE callback dispatches
  onto the Tokio runtime and replies asynchronously. On Windows the WinFsp
  adapter blocks a WinFsp dispatcher thread per callback; WinFsp bounds that
  pool, which is what bounds in-flight work. See trade-offs below.

## Why grammers instead of TDLib FFI

- **Pure Rust.** `grammers-client` / `grammers-mtsender` / `grammers-session`
  implement MTProto without a C++ build step, so cross-compilation, reproducible
  builds and the audit surface stay inside the Rust toolchain. TDLib requires
  building a large C++ library with its own toolchain for every target.
- **Maintained.** The grammers 0.12 family is actively maintained and tracks
  the Telegram schema through generated TL types.
- **Control.** RustiDrive needs specific behaviours: streamed `saveBigFilePart`
  with resume state, `exportLoginToken` for QR login, exact `FLOOD_WAIT`
  handling, and a session file it owns. These are direct API calls with
  grammers; with TDLib they would be asynchronous state machines mediated
  through JSON over FFI.
- **Smaller surface.** No embedded SQLite in the Telegram library, no extra
  threads owned by a foreign runtime, no FFI boundary in the hot path.

The cost: TDLib has a mature built update network layer and more battle-tested
reconnection logic. RustiDrive handles reconnection and retries itself in the
transfer engine and flood gate.

## Why fuser and winfsp-rs

- **`fuser`** is the maintained Rust binding to libfuse, used on Linux (FUSE 3)
  and macOS (macFUSE). `fuser::spawn_mount` runs the session on a background
  thread and the `BackgroundSession` handle unmounts on drop, which fits the
  `MountedFs` lifetime model.
- **`winfsp-rs`** wraps WinFsp, the de facto user-mode filesystem driver for
  Windows. The WinFsp `FileSystemHost` dispatches callbacks on its own bounded
  thread pool and provides the `NtStatus` mapping the adapter needs.

## Known trade-offs

- **Synchronous WinFsp bridge.** Each Windows callback calls
  `Handle::block_on` on a WinFsp dispatcher thread. This is correct but means
  the number of concurrent in-flight operations is bounded by WinFsp's pool
  rather than by RustiDrive, and a slow network read ties up a dispatcher
  thread. An asynchronous WinFsp path is on the roadmap.
- **Plaintext staging.** While a file is open for editing, its working copy in
  `<cache>/staging/` is plaintext, with owner-only permissions, even when the
  vault is on. It is removed after the upload succeeds. Encrypted staging is
  on the roadmap.
- **Names are plaintext by default.** `protect_names` is off by default; when
  off, the remote index snapshot carries real file and folder names.
- **Index on the provider.** The remote index snapshot is a small blob stored
  alongside the parts. Its size and existence are visible to the provider even
  when it is encrypted.
- **No server.** Conflict resolution is eventual (three-way merge at sync
  time), so two devices that edit the same file offline will both keep a
  version and produce a conflict copy rather than a merged file.

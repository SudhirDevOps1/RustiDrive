# RustiDrive
> **Windows is the supported platform.** RustiDrive ships as a Windows installer and a portable `.exe` (Windows 10/11 x64). The FUSE (Linux/macOS) adapter remains in the source tree but is not built, tested or released.

RustiDrive is a private cloud drive for the desktop. It stores your files in a private
Telegram channel that only your account can reach, and presents them as a real drive
(`T:` on Windows, `~/RustiDrive` on Linux and macOS) plus a file manager window. The
Rust core does the work; the Tauri 2 shell is a thin desktop wrapper with a dark UI.

RustiDrive is not a hosted service. There is no RustiDrive server, account, or
subscription. Your data goes from your machine to Telegram and back.

The desktop UI is a React 18 + TypeScript (strict) + Vite 6 + Tailwind CSS app
loaded by Tauri. It is presentation only: every piece of storage, sync,
encryption and filesystem logic runs in Rust, and the UI talks to it through
typed Tauri command wrappers.

## What it does

- **Telegram storage backend.** Files are uploaded as document messages in a private
  channel you own, in resumable 512 KiB parts. See [docs/TELEGRAM_SETUP.md](docs/TELEGRAM_SETUP.md)
  for the real per-file limits (Telegram is a transport, not unlimited storage).
- **Virtual drive.** A mounted drive letter or mount point backed by FUSE (Linux, macOS)
  or WinFsp (Windows). Files open in normal applications; reads are ranged so only the
  needed parts are fetched.
- **File manager.** Browse, search, rename, move, copy, delete, restore from the
  trash (tombstones), favorites, recent files, offline pins, duplicate finder, conflict
  list, per-file checksum verification and version history.
- **Client-side encryption ("vault").** Optional. When enabled, every file is encrypted
  before upload with XChaCha20-Poly1305 in 1 MiB chunks; file names can also be
  encrypted. See [docs/ENCRYPTION.md](docs/ENCRYPTION.md).
- **Multi-device sync.** Every device publishes an index snapshot; a three-way merge
  applies remote changes and keeps conflict copies instead of silently overwriting.
- **Transfer queue.** Bounded concurrency, priorities, bandwidth limits, exponential
  backoff, cancellation, speed and ETA, and persisted history. Interrupted Telegram
  uploads resume from the parts already confirmed.
- **Local cache.** LRU cache with a size limit (default 2 GiB), pinned offline files,
  integrity verification and optional encryption of cached copies.
- **Desktop app.** Home overview, a My Drive explorer with grid, list and
  compact views, breadcrumbs, search with filters, multi-select, context menu,
  a details panel and drag-and-drop upload; pages for Recent, Favorites,
  Offline, Transfers (pause, resume, retry, cancel), Sync, Devices, Storage
  Analytics and Help & Diagnostics; a Settings window with sections for
  General, Appearance, Storage, Telegram account, Virtual drive, Sync,
  Encryption, Cache, Transfers, Notifications, Privacy, Updates and Advanced;
  tray-driven top bar, update badge, vault lock overlay and toast notifications.
- **Image thumbnails.** PNG, JPEG, GIF, WebP and BMP only, with strict decode limits.
- **Diagnostics and updates.** Redacted diagnostics export; optional update check
  against GitHub Releases.

## Screenshots

<!-- TODO: add real screenshots here (main window, My Drive explorer, transfer queue, vault settings, virtual drive in Explorer). Do not ship placeholder images. -->

## Quick start

You need a Telegram account and your own `api_id` / `api_hash` pair from
[my.telegram.org](https://my.telegram.org) ([docs/TELEGRAM_SETUP.md](docs/TELEGRAM_SETUP.md)).
RustiDrive does not bundle an application ID; you enter yours once in the app.

### Windows

1. Install [WinFsp](https://winfsp.dev/) (required for the `T:` drive; the file manager
   works without it).
2. Download `RustiDrive-Setup-x.y.z-x64.exe` from Releases and run it. The install is
   per-user and does not ask for administrator rights. A portable single-file build is
   also published.
3. Start RustiDrive, open **Settings, Storage**, and enter the `api_id` and
   `api_hash` you noted. RustiDrive checks the pair with Telegram before saving it.
4. Go to **Settings, Telegram account**, sign in with your phone number and confirm
   the code Telegram sends you.

Details: [docs/WINDOWS_SETUP.md](docs/WINDOWS_SETUP.md).

### Linux

1. Install `fuse3` (and allow `user_allow_other` if you want other users or sandboxed
   apps to see the mount).
2. Run the AppImage, or install the `.deb` package.
3. Open **Settings, Storage**, enter your `api_id` and `api_hash`, then sign in under
   **Settings, Telegram account**.

Details: [docs/LINUX_SETUP.md](docs/LINUX_SETUP.md).

### macOS

1. Install [macFUSE](https://macfuse.github.io/).
2. Download the unsigned `RustiDrive-macos-unsigned.zip`, unpack it and open the app
   with Right-click, then Open (the build is not notarized).
3. Open **Settings, Storage**, enter your `api_id` and `api_hash`, then sign in under
   **Settings, Telegram account**.

Details: [docs/MACOS_SETUP.md](docs/MACOS_SETUP.md).

## Security

With the vault enabled, files are encrypted on your device before anything leaves it.
Telegram receives ciphertext chunks only, and every chunk is authenticated so
tampering is detected on read. Secrets (`api_hash`, phone numbers, tokens) are scrubbed
from logs and diagnostics exports.

Read the caveat before relying on this: the encryption protects the content in transit
and at rest at the provider. It does **not** protect a machine that is already
compromised, it cannot recover data if the password is lost, and unless name protection
is on, file names, sizes and counts are visible in the index that is stored on Telegram.
Full details: [docs/SECURITY.md](docs/SECURITY.md) and [docs/ENCRYPTION.md](docs/ENCRYPTION.md).

## Repository layout

A Cargo workspace; the Tauri shell in `src-tauri` composes the crates.

| Crate | Responsibility |
|---|---|
| `crates/app-core` | Errors, settings, well-known paths, logging with secret redaction, device identity, version helpers |
| `crates/storage-engine` | `StorageProvider` trait, part manifests, `ObjectStore`, `MemoryProvider` and `LocalProvider` |
| `crates/telegram-provider` | Telegram MTProto backend (grammers): login, private channel, resumable uploads, ranged reads, flood waits |
| `crates/filesystem` | `VirtualFilesystem` trait, `DriveBackend`, FUSE (fuser) and WinFsp adapters |
| `crates/encryption` | Vault, Argon2id key derivation, chunked file encryption (RDF1), key wrapping, encrypted names |
| `crates/sync-engine` | Index snapshots, three-way merge, conflict copies, tombstones, device registry |
| `crates/transfer-engine` | Bounded upload/download queue, rate limiting, backoff, history |
| `crates/cache-engine` | LRU cache, offline pins, integrity checks, optional encryption |
| `crates/metadata-store` | SQLite schema and migrations, `MetadataRepository` |
| `crates/thumbnail-engine` | Memory-bounded image thumbnails |
| `crates/platform` | Autostart, `--minimized`, opening files, power state, mount point helpers |
| `crates/diagnostics` | Redacted diagnostics report |
| `crates/update-engine` | GitHub Releases update check and installer launch (Windows) |
| `src-tauri` | Tauri 2 app: commands, state, tray, mount, shutdown |
| `frontend` | React 18 + TypeScript + Vite web UI (presentation only); typed IPC wrappers in `frontend/src/lib/ipc.ts` |
| `installer` | Inno Setup script for the Windows installer |
| `scripts` | `check-version.mjs`, `make-icns.sh` |

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Building

Requires Rust stable (1.85 or newer), Node 20, and the platform dependencies listed in
[docs/BUILD.md](docs/BUILD.md).

```sh
npm ci --prefix frontend
npm run build --prefix frontend   # tsc && vite build, writes frontend/dist/
cargo build --workspace
cargo tauri build                 # requires @tauri-apps/cli; see docs/BUILD.md
```

The Rust workspace and the frontend build independently; `cargo tauri build`
runs the frontend build itself through `beforeBuildCommand`. The frontend has
not been compiled on every developer machine yet; CI builds it with the two
`npm` commands above on each push.

## Testing

Unit and integration tests live next to the code in each crate; the storage and
metadata layers are tested against `MemoryProvider` and `LocalProvider`, so no Telegram
account is needed.

```sh
cargo test --workspace
```

CI runs this on Windows, Ubuntu and macOS for every push and pull request. The
frontend has no unit tests yet; CI type-checks it as part of `npm run build`.
There are no criterion benchmarks yet. Details: [docs/TESTING.md](docs/TESTING.md).

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Security](docs/SECURITY.md)
- [Encryption format](docs/ENCRYPTION.md)
- [Privacy](docs/PRIVACY.md)
- [Telegram setup and limits](docs/TELEGRAM_SETUP.md)
- [Windows](docs/WINDOWS_SETUP.md), [Linux](docs/LINUX_SETUP.md), [macOS](docs/MACOS_SETUP.md)
- [Build and release](docs/BUILD.md)
- [Testing](docs/TESTING.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

## License

Dual-licensed under either the [MIT license](LICENSE) or the [Apache License 2.0](LICENSE-APACHE),
at your option. Unless you explicitly state otherwise, any contribution submitted for
inclusion is licensed the same way.

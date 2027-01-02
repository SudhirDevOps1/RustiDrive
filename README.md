<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="RustiDrive" width="112" height="112" />
</p>

<h1 align="center">RustiDrive</h1>

<p align="center">
  <strong>A private cloud drive on your desktop, backed by your own Telegram account.</strong><br />
  Files live in a private Telegram channel you own, encrypted on your device before they leave it,
  and appear as a real drive letter (<code>T:\</code>) and a file manager on Windows.
</p>

<p align="center">
  <a href="https://github.com/SudhirDevOps1/RustiDrive/releases/latest"><img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0a7cff?logo=windows11&logoColor=white" alt="Windows 10 / 11 x64" /></a>
  <a href="https://github.com/SudhirDevOps1/RustiDrive/releases"><img src="https://img.shields.io/github/v/release/SudhirDevOps1/RustiDrive?include_prereleases&label=download&color=7c5cff" alt="Latest release" /></a>
  <a href="https://github.com/SudhirDevOps1/RustiDrive/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/SudhirDevOps1/RustiDrive/ci.yml?branch=main&label=CI&color=22c55e" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-94a3b8" alt="License: MIT or Apache-2.0" /></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/core-Rust-dea584?logo=rust&logoColor=black" alt="Rust" /></a>
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#download">Download</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#limitations">Limitations</a> ·
  <a href="docs/ARCHITECTURE.md">Documentation</a>
</p>

---

**Windows is the supported platform.** RustiDrive ships as a per-user installer and a portable
`.exe` for Windows 10/11 x64. A FUSE adapter for Linux and macOS remains in the source tree but
is not built, tested or released.

RustiDrive is not a hosted service. There is no RustiDrive server, account or subscription, and
the app never talks to anything except Telegram (and, if you enable it, the GitHub Releases API
for update checks). Your data goes from your machine to Telegram and back.

## Screenshots

Rendered from the production frontend build with sample data, so every screen shows real UI
rather than a mock-up. Click a screenshot to enlarge.

| Home | My Drive |
|---|---|
| <img src="docs/screenshots/home.png" alt="Home overview" /> | <img src="docs/screenshots/drive.png" alt="My Drive explorer" /> |
| Storage, quick actions, live transfers, sync state, vault status and devices. | Grid, list and compact views, breadcrumbs, filters, multi-select, context menu and a details panel. |

| Transfers | Storage analytics |
|---|---|
| <img src="docs/screenshots/transfers.png" alt="Transfers" /> | <img src="docs/screenshots/storage.png" alt="Storage analytics" /> |
| Pause, resume, retry, cancel, priorities, bandwidth history and ETA. | Usage, largest upload part, cache health and duplicate groups. |

| Sync and devices | Settings |
|---|---|
| <img src="docs/screenshots/sync.png" alt="Sync" /> | <img src="docs/screenshots/settings.png" alt="Settings" /> |
| Pending changes, revision, the device registry and conflict handling. | Fourteen sections from startup behaviour to encryption and updates. |

Dark is the default theme; a light theme is built in.

<p align="center">
  <img src="docs/screenshots/home-light.png" alt="Home in the light theme" width="690" />
</p>

More screens: [Recent](docs/screenshots/recent.png) · [Favorites](docs/screenshots/favorites.png) · [Devices](docs/screenshots/devices.png) · [Help and diagnostics](docs/screenshots/help.png)

## Features

- **Your own storage.** Files are uploaded as document messages in a private Telegram channel
  that only your account can reach. See the real per-file limits in
  [docs/TELEGRAM_SETUP.md](docs/TELEGRAM_SETUP.md); Telegram is a transport, not unlimited storage.
- **Client-side encryption (vault).** Optional. Files are encrypted before upload with
  XChaCha20-Poly1305 in 1 MiB chunks; the master key is wrapped with AES-256-GCM under an
  Argon2id key derived from your password, and file names can be encrypted too.
  Telegram only ever sees ciphertext. Details: [docs/ENCRYPTION.md](docs/ENCRYPTION.md).
- **A real drive letter.** WinFsp mounts the drive as `T:\` (configurable), so files open in
  normal applications. Reads are ranged: opening a file fetches only the parts it needs.
- **File manager.** Grid, list and compact views, search with filters, rename, move, copy,
  restore from the trash, favorites, recent files, offline pins, a duplicate finder, conflict
  resolution, per-file checksum verification and version history.
- **Multi-device sync.** Every device publishes an index snapshot. A three-way merge applies
  remote changes and keeps a conflict copy instead of silently overwriting anyone's work.
- **Transfer queue.** Bounded concurrency, priorities, upload and download bandwidth limits,
  exponential backoff with Telegram flood-wait handling, pause, resume, cancel and retry.
  Interrupted uploads continue from the parts that Telegram has already confirmed.
- **Local cache.** An LRU cache with a size limit (2 GiB by default), pinned offline files,
  integrity verification and optional encryption of cached copies.
- **Desktop integration.** Tray icon with close-to-tray, start with Windows (per-user, no
  administrator rights), auto-lock of the vault, optional update checks against GitHub
  Releases, redacted diagnostics export.
- **Premium interface.** A dark, purple-accented UI with Lucide icons, keyboard shortcuts
  (`Ctrl+K` to search) and a light theme. The UI is presentation only; all storage, sync,
  encryption and filesystem logic runs in Rust.

## Download

Get the latest build from the [Releases page](https://github.com/SudhirDevOps1/RustiDrive/releases).

| File | For |
|---|---|
| `RustiDrive-Setup-x.y.z-x64.exe` | Most users. Installs per user into `%LOCALAPPDATA%\Programs\RustiDrive`, adds Start Menu entries and optional desktop and autostart shortcuts. No administrator prompt. |
| `RustiDrive-x.y.z-portable-x64.exe` | Running without installing, for example from a USB drive. |

The installer is not code-signed yet, so Windows SmartScreen shows a warning the first time;
choose **More info, Run anyway**. Verify the download against the size shown on the release page.

## Quick start

1. **Get Telegram API credentials** (once): sign in at [my.telegram.org](https://my.telegram.org),
   open *API development tools* and note your `api_id` and `api_hash`. RustiDrive does not
   bundle an application ID; yours stays on your device.
2. **Install RustiDrive** with the setup program, then start it.
3. **Enter your credentials** under **Settings, Storage**. RustiDrive checks the pair with
   Telegram before saving it.
4. **Sign in** under **Settings, Telegram account** with your phone number and the code
   Telegram sends you. Two-step verification passwords and QR login are supported.
5. **Optional: install [WinFsp](https://winfsp.dev/rel/)** to get the `T:\` drive. The file
   manager works without it; the drive letter needs it.
6. **Optional: create a vault** under **Settings, Encryption** to encrypt files before upload.

**New here? Follow the [illustrated setup guide](docs/SETUP_GUIDE.md)**, which walks through the
same steps with a screenshot of every screen. Reference material: [docs/WINDOWS_SETUP.md](docs/WINDOWS_SETUP.md),
[docs/TELEGRAM_SETUP.md](docs/TELEGRAM_SETUP.md).

## How it works

```text
  Applications                RustiDrive (Rust core)                    Telegram
  ────────────                ──────────────────────                    ────────
  T:\ drive  ───── WinFsp ──▶ Virtual filesystem ──┐
  File manager ─── Tauri 2 ──▶ Transfer queue ─────┼──▶ Storage engine ──▶ MTProto ──▶ private channel
                                                  │     (parts, resume,      (grammers)
                              Local cache ◀───────┘      ranged reads)
                                   │
                                   └──▶ Vault: XChaCha20-Poly1305 chunks, Argon2id + AES-256-GCM key wrap
```

- **Rust workspace, 13 crates.** `app-core`, `storage-engine`, `telegram-provider`,
  `filesystem`, `encryption`, `sync-engine`, `transfer-engine`, `cache-engine`,
  `metadata-store`, `thumbnail-engine`, `platform`, `diagnostics` and `update-engine`,
  wrapped by the `src-tauri` shell. The React frontend talks to it through typed command
  wrappers in `frontend/src/lib/ipc.ts`.
- **Telegram through MTProto.** The `grammers` crate speaks Telegram's native protocol
  directly, with no Telegram Desktop, TDLib or web session involved. The session key is stored
  in your app data folder with owner-only permissions.
- **Local index.** A SQLite database holds names, sizes, manifests and history so browsing is
  instant and the drive works offline for cached files.
- **Honest limits.** Telegram caps file size per account type and throttles uploads; the app
  shows these limits instead of promising unlimited storage.

Full description: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Limitations

- **Windows only.** No Linux or macOS builds.
- **Telegram account required**, including your own `api_id` / `api_hash`.
- **Not code-signed.** SmartScreen will warn until signing is set up.
- **Early release.** Multi-device sync, conflict handling and the drive have unit tests, but
  the end-to-end flows with a live Telegram account are still being hardened. Back up
  anything you cannot afford to lose.
- **No benchmarks yet.** Performance targets are documented but not measured in CI.

## Documentation

| Document | Contents |
|---|---|
| [Setup guide](docs/SETUP_GUIDE.md) | Illustrated first-run walkthrough |
| [Windows setup](docs/WINDOWS_SETUP.md) | Install, sign in, mount the drive, troubleshoot |
| [Telegram setup and limits](docs/TELEGRAM_SETUP.md) | `api_id` / `api_hash`, login methods, real per-file limits |
| [Architecture](docs/ARCHITECTURE.md) | Crates, data flow, design decisions and trade-offs |
| [Encryption format](docs/ENCRYPTION.md) | Vault, key derivation, the RDF1 chunk format, threat model |
| [Security](docs/SECURITY.md) | What is protected, what is not, how to report an issue |
| [Privacy](docs/PRIVACY.md) | What is stored where, permissions used, network access |
| [Build and release](docs/BUILD.md) | Toolchain, build commands, CI and release process |
| [Testing](docs/TESTING.md) | Test layout, how to add tests, UI preview and screenshot tooling |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | Common errors and fixes |
| [Roadmap](docs/ROADMAP.md) | Shipped, planned and explicitly out of scope |
| [Contributing](CONTRIBUTING.md) | Development workflow and conventions |

## Development

Requires Rust stable (1.85 or newer), Node 20 and the Visual Studio C++ build tools.
[docs/BUILD.md](docs/BUILD.md) has the details.

```sh
git clone https://github.com/SudhirDevOps1/RustiDrive.git
cd RustiDrive
npm ci --prefix frontend && npm run build --prefix frontend   # type-checks and builds the UI
cargo test --workspace                                        # unit and integration tests
cargo build --release -p rustidrive --features custom-protocol # portable executable
```

The UI can be rendered and screenshotted in a normal browser without building Rust:

```sh
node scripts/ui-preview/preview.mjs        # writes docs/screenshots/*.png
```

Continuous integration runs the frontend build, a full workspace build and the test suite on
Windows for every push; pushing a `v*` tag builds the installer and portable executable and
publishes them as a GitHub release.

## License

Dual-licensed under either the [MIT license](LICENSE) or the [Apache License 2.0](LICENSE-APACHE),
at your option. Unless you explicitly state otherwise, any contribution submitted for inclusion
in RustiDrive by you shall be dual licensed as above, without additional terms or conditions.

RustiDrive is an independent project. It is not affiliated with, endorsed by, or connected to
Telegram FZ-LLC. WinFsp is a separate project by Bill Ticehurst and Jordan Russell.

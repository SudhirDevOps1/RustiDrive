# Roadmap

This page separates what is implemented and tested today from what is planned.
Nothing on the "planned" list has a date. Items move to "done" only when they
are merged and covered by tests.

## Done

- Telegram storage over MTProto (grammers): phone-code, QR and 2FA login,
  private channel creation, streamed and resumable part uploads in 512 KiB
  chunks, ranged downloads, flood-wait handling, session listing and
  "terminate other sessions".
- Provider abstraction (`StorageProvider`) with in-memory and local-directory
  providers used for testing and for the pre-sign-in Local mode.
- Client-side encryption: Argon2id key derivation, AES-256-GCM wrapped master
  key, XChaCha20-Poly1305 1 MiB chunk format (RDF1 v1) with header-bound AAD,
  optional AES-256-GCM name encryption with HMAC blind index, optional cache
  encryption, password change as a re-wrap.
- Virtual drive on Windows (WinFsp), Linux (FUSE 3) and macOS (macFUSE) with
  ranged reads, write-through via staging files, rename and delete with
  tombstones.
- Transfer queue: bounded concurrency, priorities, upload and download rate
  limits, exponential backoff, flood-wait pauses, cancellation, speed and ETA,
  persisted history.
- LRU cache with size limit, offline pins, dirty-entry protection, integrity
  verification and optional encryption.
- Multi-device sync: published index snapshots, three-way merge, conflict
  copies, tombstones, device registry, index rebuild from remote.
- File manager features: search, recent, favorites, offline pins, duplicates
  finder, conflicts page, per-file checksum verification, version history,
  restore from trash.
- Image thumbnails (PNG, JPEG, GIF, WebP, BMP) with strict decode limits.
- Redacted logging and diagnostics export.
- GitHub Releases updater on Windows with trusted-URL guard and PE header
  check; per-user Inno Setup installer; per-user autostart on all platforms.
- CI on three operating systems with version-sync check; release workflows
  for Windows, Linux and macOS.
- The web UI: a React 18 + TypeScript (strict) + Vite 6 + Tailwind app with a
  Home overview, a My Drive explorer (grid, list and compact views,
  breadcrumbs, search with filters, multi-select, context menu, details panel,
  drag-and-drop upload), Recent, Favorites and Offline pages, Transfers
  (pause, resume, retry, cancel, priority), Sync, Devices, Storage Analytics,
  a sectioned Settings window and Help & Diagnostics; typed IPC wrappers in
  `frontend/src/lib/ipc.ts`. It is built by CI on every push; it has not yet
  been compiled on every developer machine and has no unit tests.
- Documentation set (architecture, security, encryption format, privacy,
  platform setup, build, testing, troubleshooting).

## Not done yet

These are often assumed to exist and do not:

- Frontend unit tests (no test runner is configured).
- Lock on sleep. The setting is stored but has no effect yet (see below).
- Criterion benchmarks.
- Code signing (Windows) and notarization (macOS).
- Live Telegram integration tests.
- An updater on Linux and macOS.

## Planned

### Reliability and performance

- **Async WinFsp adapter.** Today each Windows callback blocks a WinFsp
  dispatcher thread while it waits on Tokio. Move to the async WinFsp interface
  so in-flight operations are bounded by RustiDrive rather than by WinFsp's
  thread pool.
- **Encrypted staging.** Working copies of files open for editing are plaintext
  in `<cache>/staging/`. Encrypt them with the cache key and decrypt on read so
  an unmounted cache never holds plaintext.
- **Lock-on-sleep detection.** `lock_on_sleep` is a setting today but nothing
  reads it: `platform::power` only reports battery state. Wire sleep and resume
  signals (Windows power events, logind `PrepareForSleep`, macOS
  `NSWorkspaceDidWakeNotification`) to lock the vault on sleep.
- **Criterion benchmarks** for encryption throughput, ranged decryption,
  manifest planning and cache eviction, so regressions are visible.
- **Parallel chunk upload within a part** where Telegram allows it.

### Features

- **Video and PDF thumbnails.** Deferred until a renderer with an acceptable
  attack surface and memory bound is chosen; nothing downloaded is executed
  today, and that stays a requirement.
- **Shared links and a sharing page** for giving other people read access to
  selected files without sharing the storage channel.
- **Additional storage providers** behind `StorageProvider`: S3-compatible
  object storage and WebDAV first. The Telegram provider already proves the
  trait is sufficient; the UI needs a provider selector and per-provider
  settings.
- **Selective sync** (choose which folders are indexed on a device).

### Distribution

- **Code signing** for Windows (Authenticode) and **notarization** for macOS so
  SmartScreen and Gatekeeper warnings disappear and the updater can verify a
  signature instead of only an `MZ` header.
- **Updater on Linux and macOS** (AppImage replacement, signed `.app` swap).
- **Reproducible builds**: pinned toolchain and documented bundle steps.

### Hardening

- Encrypted index by default when the vault is on (today name protection is
  opt-in).
- Per-part checksums verified on every ranged read, not only on explicit
  "verify checksum".
- Rate-limit and lock-out feedback after repeated wrong passwords.

# Contributing to RustiDrive

Thanks for helping. This document covers the conventions the maintainers expect in
patches. For how the pieces fit together, read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Getting started

1. Fork and clone the repository.
2. Build and test once before changing anything:

   ```sh
   npm ci --prefix frontend
   cargo build --workspace
   cargo test --workspace
   ```

   See [docs/BUILD.md](docs/BUILD.md) for platform prerequisites.

3. Discuss larger changes in an issue before writing a lot of code, especially
   anything that touches the on-wire formats (RDF1, index snapshots) or the
   database schema.

## Rust conventions

- **Errors.** Library code returns `rustidrive_app_core::Result` with
  `RustDriveError`, or a crate-local `thiserror` enum that converts into it.
  Do not use `anyhow` in crate public APIs and do not use `String` errors.
- **No `unwrap` / `expect` on runtime paths.** They are acceptable in tests and
  after an infallible construction (for example parsing a byte array you just
  built). Anything that depends on user input, the network, a file or Telegram
  must return an error.
- **Never block the async runtime.** Filesystem callbacks, Tauri commands and
  the transfer queue run on Tokio; use `tokio::fs` and async channel operations.
  The one deliberate exception is the WinFsp adapter, which blocks a WinFsp
  dispatcher thread per callback (see the trade-offs section of the architecture
  document).
- **Secrets.** Never log or format `api_hash`, phone numbers, session data,
  passwords or master keys. Use `rustidrive_app_core::redact::SecretString` for
  new secret-bearing types. Add a redaction test if you add a new secret shape.
- **Telegram is one provider.** Only `crates/telegram-provider` may import
  `grammers`. Everything else talks to the `StorageProvider` trait.
- **Crypto.** Do not add new primitives or hand-roll constructions. Changes to
  `crates/encryption` need a written rationale and tests that show tampering
  is rejected.
- **Tests are required** for bug fixes and new behaviour. Use `MemoryProvider`
  (`rustidrive_storage-engine::memory`) or `LocalProvider` for storage tests and
  a temporary SQLite file for repository tests. Do not write tests that need a
  real Telegram account.
- **Format and lint.** Run `cargo fmt --all` and make sure `cargo clippy
  --workspace --all-targets` has no new warnings before you push.
- **Dependencies.** Prefer crates already in `[workspace.dependencies]`. Adding a
  dependency to `crates/encryption`, `crates/telegram-provider` or `src-tauri`
  needs justification in the pull request; see the dependency policy in
  [docs/SECURITY.md](docs/SECURITY.md).

## Frontend conventions

- TypeScript with `strict` enabled. No `any` unless it is isolated and commented.
- Call the backend only through the typed wrappers in
  `frontend/src/lib/ipc.ts`; do not call `invoke` from components, and do not
  reach into Rust internals from UI code.
- Do not put secrets (`api_hash`, passwords, unlock keys) in component state
  longer than needed, in `localStorage`, or in console output.
- Keep the UI themeable through the existing tokens; the default theme is dark
  and there is a light theme.
- No new npm dependencies without justification in the pull request. The UI
  bundle ships to every user and each dependency is part of the attack surface.

## Commit and pull request flow

1. Create a branch from `main` (`fix/flood-wait-retry`, `feat/pdf-preview`).
2. Make focused commits. The subject line should say what changed and why in
   under about 72 characters.
3. Make sure `cargo test --workspace`, `cargo build --workspace --all-targets`
   and `node scripts/check-version.mjs` pass locally.
4. Open a pull request against `main`. Describe the problem, the change, how you
   tested it, and any user-visible behaviour differences. Screenshots help for
   UI changes.
5. Keep the pull request up to date with `main`; CI must be green on all three
   operating systems before merge.

Do not commit build output (`target/`, `node_modules/`, `frontend/dist/`),
generated Tauri schemas, session files, or any real `api_hash`.

## Version bumps

The version string must be identical in all three files:

- `Cargo.toml` (`[workspace.package] version`)
- `frontend/package.json` (`version`; `src-tauri/tauri.conf.json` reads it from there)
- `installer/version.iss` (`FallbackVersion`)

Use plain `X.Y.Z` SemVer with no pre-release suffix. `scripts/check-version.mjs`
compares the three files and fails on any difference or non-plain version; CI
runs it as the first job and every other job waits for it. Bump all three in the
same commit. Releases are cut by tagging `vX.Y.Z`; see [docs/BUILD.md](docs/BUILD.md).

## Reporting security issues

Please do not open public issues for vulnerabilities. See the reporting policy in
[docs/SECURITY.md](docs/SECURITY.md).

## License

By contributing you agree that your contributions are licensed under
`MIT OR Apache-2.0`, the same as the rest of the project.

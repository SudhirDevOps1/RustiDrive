# Build and release

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust | stable, 1.85 or newer | `rust-version = "1.85"` in the workspace manifest; edition 2021 |
| Node.js | 20 | Only needed for the frontend and the version check script |
| Tauri CLI | 2.x | `cargo install tauri-cli --version '^2'` or the npm package `@tauri-apps/cli`; needed for `cargo tauri build` only |

Platform packages:

- **Windows** (the only supported build host): Visual Studio Build Tools with the
  C++ workload and the WebView2 runtime (the installer downloads the bootstrapper
  if it is missing); Inno Setup 6 for the installer. GitHub Actions
  `windows-latest` has everything except Inno Setup, which the release workflow
  installs with `choco install innosetup`.
- The [WinFsp](https://winfsp.dev/) DLL is delay-loaded: the app builds and runs
  without it, only the `T:` drive needs it at run time.

No `rust-toolchain.toml` is pinned; CI uses the current stable toolchain.

## Frontend

`frontend/` is a React 18 + TypeScript (strict) + Vite 6 + Tailwind CSS 3.4
app. `package.json` carries the application version (the Tauri config reads it
from there) and two scripts that matter for building:

| Command | What it does |
|---|---|
| `npm ci --prefix frontend` | Installs exactly `frontend/package-lock.json` |
| `npm run build --prefix frontend` | `tsc && vite build`: type-checks the whole app, then writes `frontend/dist/` |
| `npm run typecheck --prefix frontend` | `tsc --noEmit` only, for a fast check while editing |
| `npm run dev --prefix frontend` | Vite dev server on port 1420; used by `cargo tauri dev` |

The frontend depends on `@tauri-apps/api` and the dialog and notification
plugins (the only bridge to Rust) and on `lucide-react` for icons. It has not
been compiled on every developer machine yet; CI builds it with the first two
commands on every push and pull request, so a green CI run is the reference
for "it builds".

The commands below are exactly what CI runs.

## Build commands

```sh
# 1. Frontend (required for the Tauri shell and the release bundles)
npm ci --prefix frontend
npm run build --prefix frontend          # tsc && vite build, writes frontend/dist/

# 2. Rust workspace: all crates, debug build
cargo build --workspace

# 3. Also compile tests and examples
cargo build --workspace --all-targets

# 4. Desktop bundles
cargo build --release -p rustidrive --features custom-protocol   # Windows portable executable
```

`cargo tauri build` runs `beforeBuildCommand` (`npm --prefix ../frontend run build`)
itself, so step 1 is redundant for that command but useful on its own. For
iterating on the UI with hot reload use `cargo tauri dev`, which runs
`npm --prefix ../frontend run dev` and points the window at
`http://localhost:1420`.

Release profile (`[profile.release]` in `Cargo.toml`) enables LTO and
`codegen-units = 1`; expect a long first build.

## Windows installer (Inno Setup)

The portable executable is `target/release/rustidrive.exe`. The installer is
compiled from `installer/rustidrive.iss`:

```powershell
cargo build --release -p rustidrive --features custom-protocol
$version = (Get-Content frontend\package.json | ConvertFrom-Json).version
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" `
  /DAppVersion=$version `
  /DRustTargetDir="$PWD\target\release" `
  installer\rustidrive.iss /O"dist"
```

Output: `dist/RustiDrive-Setup-<version>-x64.exe`. The script is per-user
(`PrivilegesRequired=lowest`) and writes only to `{localappdata}\Programs\RustiDrive`
and the HKCU Run key. `installer/version.iss` falls back to `1.0.0` when
`AppVersion` is not passed.

## Release process

1. **Bump the version in all three files** in one commit:
   `Cargo.toml` (`[workspace.package] version`), `frontend/package.json`
   (`version`), `installer/version.iss` (`FallbackVersion`). Plain `X.Y.Z`.
2. Verify locally: `node scripts/check-version.mjs`, then
   `cargo test --workspace`.
3. Open and merge a pull request to `main`; the Windows CI must pass.
4. Tag the merge commit and push the tag:

   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

5. A tag matching `v*` starts one workflow:

   | Workflow | Runner | Produces |
   |---|---|---|
   | `windows-ci.yml` ("Windows Release") | `windows-latest` | `RustiDrive-<v>-portable-x64.exe`, `RustiDrive-Setup-<v>-x64.exe` |

   It runs `cargo test --workspace` before building, uploads both files as a
   workflow artifact and attaches them to a GitHub Release for the tag with
   generated release notes. A tag containing a hyphen (for example
   `v1.1.0-rc1`) marks the release as a pre-release. The workflow also accepts
   `workflow_dispatch` for a dry run that only uploads the artifact.
6. Update the release notes with the notable changes and the known
   limitations, then announce.

### CI (`ci.yml`)

Runs on every push to `main` and every pull request:

- `version-sync`: `node scripts/check-version.mjs`. Every other job `needs`
  this one.
- `frontend` on `windows-latest`: `npm ci` and `npm run build` (the TypeScript
  type check).
- `rust` on `windows-latest`: `cargo check --all-targets` for every crate in
  turn (so one run reports errors from all crates), then
  `cargo build --workspace --all-targets` and
  `cargo test --workspace --no-fail-fast`.

## Reproducibility

- `Cargo.lock` is not committed; CI resolves `major.minor` requirements on
  every run, so patch versions of dependencies can move between builds.
- `frontend/package-lock.json` must be committed and CI uses `npm ci`, so
  the frontend tree is pinned too.
- rusqlite is built with the `bundled` feature, so the SQLite version comes
  from the lock file rather than the host.
- Builds are **not bit-for-bit reproducible**: the stable toolchain moves,
  the Tauri bundler embeds timestamps, and the Windows binaries are not
  signed. Users should download release assets only from the project's
  GitHub Releases page.

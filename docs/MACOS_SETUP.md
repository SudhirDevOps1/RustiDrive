# macOS setup

The macOS build is **not signed or notarized**. You have to bypass Gatekeeper
once per copy, and the app will not auto-update; download new versions from the
Releases page.

## Requirements

- A macOS version supported by Tauri 2 and WebKit (the release workflow builds
  on GitHub's `macos-latest` runner; check the release asset name for the
  architecture you need).
- [macFUSE](https://macfuse.github.io/) for the virtual drive. Its installer
  needs administrator rights; on Apple Silicon its kernel extension must be
  approved once in Recovery OS as the macFUSE installer instructs.
- A Telegram account and your own `api_id` / `api_hash`
  ([TELEGRAM_SETUP.md](TELEGRAM_SETUP.md)).

## Install

1. Install macFUSE from <https://macfuse.github.io/> and follow its prompts
   (including the kernel-extension approval step on Apple Silicon).
2. Download `RustiDrive-macos-unsigned.zip` from Releases and unpack it. Move
   `RustiDrive.app` to `/Applications` if you like.
3. Set `RUSTIDRIVE_API_HASH` before launching. The simplest way is to start it
   from a terminal:

   ```sh
   export RUSTIDRIVE_API_HASH=your_api_hash
   open -a RustiDrive
   ```

   Alternatively add an `EnvironmentVariables` dictionary to the LaunchAgent
   plist described below.

## Gatekeeper

Because the app is unsigned, double-clicking shows
"RustiDrive" cannot be opened because the developer cannot be verified
(or "Apple could not verify..."). Either:

- Right-click (or Control-click) `RustiDrive.app`, choose **Open**, and
  confirm **Open** in the dialog. Do this once; afterwards it launches
  normally. Or
- Remove the quarantine attribute from the terminal:

  ```sh
  xattr -dr com.apple.quarantine /Applications/RustiDrive.app
  ```

Verify the download against the Releases page before doing either. Code
signing and notarization are on the roadmap.

## Mount point

- Default mount point is `~/RustiDrive`.
- macFUSE mounts can be slow to appear in Finder the first time. If Finder does
  show the volume, use **Open drive** in the app or press Cmd+Shift+G in
  Finder and type the path.
- Change the mount point in Settings to an empty directory you own.

## Autostart

The in-app toggle writes
`~/Library/LaunchAgents/<bundle id>.plist` with `RunAtLoad` and `--minimized`,
so the app starts at login without a window. The agent inherits the environment
only if you set `RUSTIDRIVE_API_HASH` in it; otherwise sign-in-related calls
fail until the variable is available to the running process.

## Limitations

- No automatic updates. The updater is Windows-only; on macOS it is not
  offered. Update by downloading the new zip and replacing the app.
- No notarization. Each new download needs the Gatekeeper step again.
- macFUSE must be installed separately and approved once; there is no bundled
  filesystem driver. Applications sandboxed by the App Store cannot read
  user-level macFUSE mounts.
- The updater in this release is Windows-only (it launches an Inno Setup
  installer), so it is not offered on macOS.

## Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| "cannot be opened because the developer cannot be verified" | Unsigned app | Right-click, Open; or `xattr` as above |
| Mount fails with "macFUSE is not installed" or a kext error | macFUSE missing or its kernel extension not approved | Install macFUSE and approve it in Recovery OS if on Apple Silicon |
| Mount fails with "mount point busy" | Directory in use or already mounted | Unmount in the app, or `umount ~/RustiDrive`, then mount again |
| Finder does not show the volume | Finder caches volumes | Open the path directly; relaunch Finder if needed |
| App cannot reach Telegram | Network or firewall | Check the macOS firewall prompt and allow the app |

## Uninstall

Quit RustiDrive and delete `RustiDrive.app`. User data is in
`~/Library/Application Support/RustiDrive` and `~/Library/Caches/RustiDrive`;
delete both to remove everything, plus the LaunchAgent plist if autostart was
enabled. macFUSE is a separate product with its own uninstaller.

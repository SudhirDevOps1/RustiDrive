# Windows setup

## Requirements

- Windows 10 or 11, 64-bit.
- [WinFsp](https://winfsp.dev/) for the virtual drive (`T:` by default). It is optional: RustiDrive starts and the file manager works without it, and the drive letter needs it. The
  file manager, transfers and sync work without it; only the drive letter
  needs it.
- A Telegram account and your own `api_id` / `api_hash`
  ([TELEGRAM_SETUP.md](TELEGRAM_SETUP.md)).

## Install (per-user, no administrator)

1. Install WinFsp if you want the virtual drive. Its installer needs
   administrator rights once; RustiDrive does not.
2. Download `RustiDrive-Setup-x.y.z-x64.exe` from the Releases page and run it.
3. Keep **Start automatically when Windows starts** selected if you want the
   drive available after sign-in. A desktop icon is optional.
4. Start RustiDrive from the Start menu, open **Settings, Storage** and enter
   the `api_id` and `api_hash` you noted. Then sign in under **Settings,
   Telegram account**.

The installer places a single `rustidrive.exe` under
`%LOCALAPPDATA%\Programs\RustiDrive`, writes no services and no drivers, and
adds at most one per-user registry value (see Autostart). During an upgrade it
closes any running RustiDrive, including the tray instance, before replacing
the file.

## Portable

Releases also include `RustiDrive-x.y.z-portable-x64.exe`. It is the same
executable without an installer. Run it from any folder; settings, cache and
the database go to the same per-user directories as the installed build unless
you set `RUSTIDRIVE_HOME` to a folder, in which case everything is kept under
that folder. WinFsp is still required for the drive letter.

## WinFsp

1. Download the WinFsp installer from <https://winfsp.dev/> and run it. The
   default options are sufficient.
2. Reboot is not usually required, but sign out and back in if the drive does
   not appear after installation.
3. In RustiDrive open **Drive** and click **Mount**. The drive appears as
   `RustiDrive (T:)` in Explorer. **Auto-mount on start** is on by default.

### Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| "WinFsp is not installed" when mounting | WinFsp missing or installed after RustiDrive started | Install WinFsp, restart RustiDrive |
| Mount fails with "drive letter busy" or the drive opens the wrong thing | Another device or mapped drive already uses `T:` | Change the drive letter in Settings, or disconnect the conflicting drive |
| Drive appears but Explorer shows it empty for a while | Index not synced yet | Click **Sync now**; check the Account page is signed in |
| Mount does not survive sleep or resume | The mount was lost while suspended | Remount from **Drive**; the app shows the current mount state |

## SmartScreen

The installer and executable are **not code-signed**. On first run Windows
SmartScreen shows "Windows protected your PC" or "Unknown publisher". This is
expected for an unsigned build. Verify the download by checking the file name
and size against the Releases page, then choose **More info, Run anyway**.
Code signing is on the roadmap.

## Autostart

- The installer task and the in-app **Start with Windows** toggle both write
  one value under
  `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`
  named `RustiDrive` with data `"<install dir>\rustidrive.exe" --minimized`.
- Nothing is written under `HKEY_LOCAL_MACHINE`; no administrator is needed.
- Disabling the toggle or uninstalling removes the value.
- `--minimized` starts the app in the notification area without showing the
  window.

## In-app updater

With **Check for updates** enabled, the app polls the GitHub Releases API for
the latest release and compares it to the running version. If a newer release
is found, **Install update** does the following:

1. Selects the asset named `RustiDrive-Setup-<version>-x64.exe`.
2. Refuses any download URL that does not start with
   `https://github.com/<owner>/<repo>/releases/download/` (no http, no other
   host, no query string, no credentials in the URL).
3. Streams the installer to a file, checking progress and size (must be above
   1 MiB), then verifies that the file starts with the `MZ` header before
   renaming it to `.exe`.
4. Launches it with `/SILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS`, which
   closes RustiDrive, installs, and starts the new version.

The updater does not verify a signature. The installer is unsigned; the
`MZ` check and URL guard only ensure a Windows executable came from the
repository's release page over HTTPS. If you prefer, download the installer
yourself and run it. A **Skip this version** option hides a specific release.

## Uninstall

- Run **RustiDrive, Uninstall** from the Start menu, or **Apps, Installed apps**
  in Settings. No administrator is required.
- The uninstaller stops the running app, removes the program folder, shortcuts
  and the autostart value.
- The cache directory `%LOCALAPPDATA%\RustiDrive\Cache` is removed, including
  offline copies.
- **User data is kept**: settings, the Telegram session, `vault.json`, the
  metadata index and logs under `%APPDATA%\RustiDrive`. Delete that folder to
  remove everything. Remember to revoke the session in Telegram
  ([TELEGRAM_SETUP.md](TELEGRAM_SETUP.md)) and delete the storage channel if
  you no longer want the data on Telegram.

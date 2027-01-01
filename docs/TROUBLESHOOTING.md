# Troubleshooting

Look up the symptom, check the cause, apply the fix. If nothing here helps,
export a diagnostics report (**Diagnostics, Export**) and attach it to a bug
report after reviewing it; see [PRIVACY.md](PRIVACY.md) for what it contains.

## Mounting and the virtual drive

| Symptom | Cause | Fix |
|---|---|---|
| Mount fails with "WinFsp is not installed" (Windows) | The user-mode filesystem driver is missing | Install WinFsp from <https://winfsp.dev>, restart RustiDrive |
| Mount fails with `/dev/fuse: Permission denied` (Linux) | `fusermount3` is not usable by your user | Install `fuse3`; on older distributions add yourself to the `fuse` group and sign in again. See [LINUX_SETUP.md](LINUX_SETUP.md) |
| Mount fails with "macFUSE is not installed" or a kernel-extension error (macOS) | macFUSE missing or not approved | Install macFUSE and approve its extension. See [MACOS_SETUP.md](MACOS_SETUP.md) |
| Mount fails with "drive letter in use" (Windows) | Another drive already uses the configured letter | Settings, choose a different drive letter, mount again |
| Mount fails with "mount point busy" or "not empty" (Linux/macOS) | The directory is in use or contains files | Unmount stale mounts (`fusermount3 -u` / `umount`), or point to an empty directory you own |
| Sandbox or Flatpak applications cannot see the mount (Linux) | FUSE mounts are private to the mounting user by default | Enable `user_allow_other` in `/etc/fuse.conf`, or use the in-app file manager |
| The drive shows old or missing files | The local index has not synced | Click **Sync now**; check that the account is signed in and the network is up |
| The drive vanished after sleep or resume | The mount was lost while suspended | Unmount, then mount again from **Drive** |
| Explorer or Finder shows the drive but opening a file says it is unavailable | Nothing is cached and the provider is unreachable | Check the connection; pin files for offline use if you need them without network |

## Transfers

| Symptom | Cause | Fix |
|---|---|---|
| Transfers are slow | Telegram uploads are sequential 512 KiB requests; a full 1900 MiB part is about 3900 requests. A bandwidth limit may also be set | Remove the upload/download limit in Settings, use a wired or faster link, and let large files run; the queue resumes interrupted parts |
| Transfers are paused and show a flood wait | Telegram returned `FLOOD_WAIT_n` | Wait for the stated time. Do not restart the app repeatedly; each restart begins the wait again. See [TELEGRAM_SETUP.md](TELEGRAM_SETUP.md) |
| An upload stops at exactly the same size every time | The part would exceed the account's per-file limit (2000 MiB standard, 4000 MiB Premium) | Lower the part size in settings so the file splits into more parts |
| A transfer fails with "file is not uploaded yet" | The file exists in the index but has no uploaded manifest yet: it is a brand-new file still being written, or its upload failed | Check the transfer queue for a failed item and retry; for a file you are editing, close it so the upload can start |
| Downloads fail with "short read" | The remote part is smaller than the manifest says, usually because the channel message was edited or deleted | Retry. If it persists, the data on Telegram is damaged; restore from a copy |
| Transfers never start | The vault is locked, or the provider is in Local mode | Unlock the vault; sign in to Telegram (Account page) |

## Vault and encryption

| Symptom | Cause | Fix |
|---|---|---|
| "Vault is locked" | The auto-lock timer fired (default 15 minutes) or you locked it manually. Note: the "lock on sleep" setting exists but is not yet wired to sleep events, so sleeping does not currently lock the vault | Enter the password to unlock. Adjust or disable auto-lock in Settings |
| Unlock fails with "wrong password" | Wrong password, or `vault.json` was altered | There is no recovery. Restore `vault.json` from a backup if you have one; otherwise the encrypted files are unrecoverable. See [ENCRYPTION.md](ENCRYPTION.md) |
| A read fails with "authentication failed" | The chunk on the provider was modified, truncated, or belongs to a different vault | Run **Verify checksum** on the file. If the data is damaged, restore from a copy |
| Files uploaded before enabling the vault are still readable by Telegram | Enabling the vault does not re-encrypt existing data | Download and re-upload them (or move them out and back) to store them encrypted |

## Updates

| Symptom | Cause | Fix |
|---|---|---|
| "Update download refused" | The asset URL did not match `https://github.com/<owner>/<repo>/releases/download/`, or the file failed the `MZ` / size check | Download the installer manually from the Releases page and run it. Report the release if the asset looks wrong |
| "Windows protected your PC" / "Unknown publisher" | The installer is not code-signed | Verify the file against the Releases page, then **More info, Run anyway**. See [WINDOWS_SETUP.md](WINDOWS_SETUP.md) |
| No update offered on macOS or Linux | The in-app updater is Windows-only | Download the new version from Releases |
| The same update keeps being offered | The installer did not replace the running copy, or a portable build is in use | Close RustiDrive (including the tray icon) and install again; portable users must replace the executable themselves |

## Sync and metadata

| Symptom | Cause | Fix |
|---|---|---|
| "Database schema vN is newer than this build supports" | You opened a database written by a newer RustiDrive with an older build | Upgrade to the latest release. Do not delete `metadata.db`; it holds your index |
| "Duplicate name" when creating or renaming | Two entries in one folder share a name (case-insensitive) | Choose a different name. Rename the other entry first |
| Files named `Report (conflict from DESKTOP-2 at 2026-01-01 12-00).pdf` appeared | Two devices changed the same file while at least one was offline. RustiDrive keeps your local version and adds a copy holding the other device's version | Compare both, keep what you want, delete the other. Nothing was silently overwritten; the **Conflicts** page lists them |
| A file deleted on one device came back | It was edited on another device before the deletion synced; an edit wins over a remote deletion | Delete it again once both devices have synced |
| A file deleted on one device disappeared everywhere | Deletion is a tombstone that propagates; this is intended | Use **Restore** from the trash in the file manager |
| "Encrypted index requires an unlocked vault" | Name protection is on but this device's vault is locked | Unlock the vault, then sync |

## Offline and connectivity

| Symptom | Cause | Fix |
|---|---|---|
| The app shows **Offline** | No connectivity to Telegram, or the session was revoked | Check the network. If the session was terminated (Telegram, Settings, Devices), sign in again |
| Nothing downloads but the drive still lists files | The listing comes from the local index; the data needs the network | Reconnect, or pin files for offline access before going offline |
| Sync does nothing for a long time | Sync runs every 15 minutes by default | Click **Sync now**, or lower the interval in Settings |
| The storage channel was deleted in Telegram | Data lived only in that channel | Restore from copies you have elsewhere. A new channel is created on next start. See [TELEGRAM_SETUP.md](TELEGRAM_SETUP.md) |

## Getting more information

- **Diagnostics, Export report**: integrity checks, provider health, cache and
  mount state, and a redacted log tail.
- Log files: `%APPDATA%\RustiDrive\logs` on Windows,
  `~/.cache/rustidrive/logs` on Linux and macOS.
- Set `RUST_LOG=rustidrive=debug` before starting for verbose logs. Secrets
  are redacted, but file names are not; review before sharing.

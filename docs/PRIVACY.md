# Privacy

RustiDrive has no company server, no account system and no analytics. This page
lists exactly what stays on your machine, what the outside world can see, and
the two network features you can switch off.

## Telemetry and analytics

- **Off by default, and there is nothing to turn on.** The binaries contain no
  telemetry or analytics SDK and no crash reporter that uploads anything.
- The metadata database has an `analytics` table; it stores local usage counters
  shown in the app (recent files, transfer totals) and is never transmitted.
- The app does not set cookies, use advertising identifiers or embed third-party
  web content.

## Network connections

| Destination | When | What is sent |
|---|---|---|
| Telegram MTProto servers (`api.telegram.org` DCs, direct) | While signed in and the app is running | Your phone number or QR login token during sign-in, then storage protocol calls carrying encrypted or plaintext file parts depending on the vault setting |
| `api.github.com` | Only if "Check for updates" is enabled | One unauthenticated HTTP GET to `/repos/<owner>/<repo>/releases/latest`. No machine identifier, no version of the running app is sent; the comparison happens locally |
| `github.com` (release download URL) | Only when you click "Install update" | A streamed GET of the installer from the repository's `releases/download/` path |

Both GitHub calls are disabled by turning off **Check for updates** in settings.
Signing out of Telegram stops all traffic to Telegram; the mount then serves
only cached and offline files.

## What is stored locally

All paths are per user. `RUSTIDRIVE_HOME` overrides the root for portable
builds and tests.

| Data | Windows | Linux | macOS | Notes |
|---|---|---|---|---|
| Settings | `%APPDATA%\RustiDrive\settings.json` | `$XDG_CONFIG_HOME/rustidrive/settings.json` | `~/Library/Application Support/RustiDrive/settings.json` | Includes your `api_id` and `api_hash` (entered in Settings, Storage), drive letter, limits, feature toggles. Never contains the phone number, the vault password or any master key. `settings_export` leaves the `api_hash` out; the `api_hash` is never sent back to the UI |
| Telegram session | `%APPDATA%\RustiDrive\telegram-session.sqlite` | `$XDG_DATA_HOME/rustidrive/telegram-session.sqlite` | `~/Library/Application Support/RustiDrive/telegram-session.sqlite` | Auth key that grants access to the account. Owner-only permissions |
| Metadata index | `%APPDATA%\RustiDrive\metadata.db` | `$XDG_DATA_HOME/rustidrive/metadata.db` | `~/Library/Application Support/RustiDrive/metadata.db` | File and folder names, sizes, mtimes, manifests, device list, transfer history |
| Vault | `%APPDATA%\RustiDrive\vault.json` | `$XDG_DATA_HOME/rustidrive/vault.json` | `~/Library/Application Support/RustiDrive/vault.json` | Password-wrapped master key, KDF parameters |
| Cache key | `%APPDATA%\RustiDrive\cache.key` | `$XDG_DATA_HOME/rustidrive/cache.key` | `~/Library/Application Support/RustiDrive/cache.key` | 32-byte key for the encrypted cache |
| Device id | `%APPDATA%\RustiDrive\device.id` | `$XDG_DATA_HOME/rustidrive/device.id` | `~/Library/Application Support/RustiDrive/device.id` | Random id used to attribute changes during sync |
| File cache and staging | `%LOCALAPPDATA%\RustiDrive\cache\` | `$XDG_CACHE_HOME/rustidrive/` | `~/Library/Caches/RustiDrive/` | Cached file contents (encrypted if that option is on); staging copies of files open for editing are plaintext |
| Logs | `%APPDATA%\RustiDrive\logs\` | `$XDG_CACHE_HOME/rustidrive/logs/` | `~/Library/Caches/RustiDrive/logs/` | Redacted, owner-only |
| Autostart entry | `HKCU\...\Run` value | `~/.config/autostart/rustidrive.desktop` | `~/Library/LaunchAgents/<bundle id>.plist` | Only if enabled |

The **Local** provider mode, used before you sign in with Telegram, keeps files
under `local-store/` in the data directory.

## What Telegram sees

- Document messages in a private channel created by your account, named from
  the setting "channel title" (default `RustiDrive`). The channel description is
  "RustiDrive private storage. Do not delete."
- For each stored part: its size (at most 1900 MiB by default), the time it
  was uploaded, and the account that uploaded it.
- File **contents**: ciphertext if the vault is enabled, otherwise the raw
  bytes. Enabling the vault does not retroactively encrypt files uploaded
  before it was enabled.
- File and folder **names**: plaintext unless name protection is enabled. With
  name protection, the index snapshot stores `$rd1$...` values plus an HMAC
  blind index that still reveals whether two names are equal.
- The index snapshot blob, thumbnail blobs (if any) and their sizes.
- Normal MTProto metadata: your account, the client `api_id`, and IP
  addresses, as with any Telegram client.

Telegram does not see your password, master key or any decrypted content when
the vault is enabled.

## Diagnostics export

- Manual only. The app never uploads a diagnostics report.
- **Export diagnostics** produces a file containing integrity check results,
  provider health, cache and mount state, and the tail of the log. Every string
  is passed through the same redaction used for logs: `api_hash`, phone
  numbers, bearer tokens, long hex strings and GitHub-style tokens are replaced
  with `REDACTED`.
- Review the file before sharing it. Redaction is pattern-based and cannot
  guarantee that a secret in an unexpected format is removed; file and folder
  names are **not** redacted because they are needed to diagnose issues.

## Permissions used

| Platform | Requirement | Why |
|---|---|---|
| Windows | WinFsp (installed separately) | User-mode filesystem driver for the `T:` drive. No administrator rights for RustiDrive itself |
| Linux | `fusermount3` (setuid, shipped with fuse3) | Unprivileged FUSE mounts |
| macOS | macFUSE (installed separately; its installer needs administrator rights once) | FUSE on macOS |
| All | Network access | Telegram, optional GitHub update check |

The app does not request access to contacts, camera, microphone, location or
files outside its own directories and the paths you explicitly upload from.

## Removing your data

- Uninstalling keeps settings, session, vault and index so a reinstall resumes
  where you left off; the Windows installer removes the cache directory only.
- To delete everything, uninstall, then remove the config, data and cache
  directories listed above, and delete the storage channel in Telegram. Logging
  out of the account in the app revokes the local session; "Terminate other
  sessions" revokes the rest through Telegram.

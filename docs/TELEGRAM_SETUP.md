# Telegram setup and limits

RustiDrive uses Telegram as a transport: it stores your files as documents in a
private channel that belongs to your account. There is no RustiDrive server.
This page explains how to get the API credentials, how they are used, and what
the real limits are.

## 1. Get an `api_id` and `api_hash`

Every Telegram client must identify itself with an application ID. RustiDrive
does not ship one; you create your own.

1. Sign in at <https://my.telegram.org> with the phone number of the account
   you will use.
2. Open **API development tools** and fill in the form (app name, short name,
   platform). You can leave the URL fields empty.
3. The page shows **App api_id** (a number) and **App api_hash** (32 hex
   characters). Note both.

Keep the `api_hash` private. Treat it like a password for the app identity.

## 2. How RustiDrive uses the credentials

- `api_id` is entered in the app settings and stored in `settings.json`.
- `api_hash` is **not** stored by the app and is not bundled in the binary.
  The app reads it from the environment variable `RUSTIDRIVE_API_HASH` when it
  needs it. Set it before starting RustiDrive:

  | Platform | How |
  |---|---|
  | Windows | `setx RUSTIDRIVE_API_HASH your_api_hash` in a terminal, then start RustiDrive from a new window. For a portable build, a small `.cmd` launcher that sets the variable and starts the exe works too |
  | Linux | `export RUSTIDRIVE_API_HASH=your_api_hash` in your shell profile, or prefix the launcher with the assignment |
  | macOS | Launch from a terminal with the variable set, or set it in the LaunchAgent plist (`EnvironmentVariables`) if you use autostart |

- The `api_hash` is sent to Telegram in exactly two calls:
  `auth.exportLoginToken` (QR login, and the credential check when you save the
  `api_id`) and `auth.sendCode` (phone-number login). It is never written to
  settings, logs or diagnostics; the redaction filter replaces it with
  `REDACTED` if a library error ever echoes it.
- Without the variable, login attempts fail with an "api_hash" error. The
  credential check validates the shape first (32 hex characters) before any
  network call.

## 3. Sign in

1. Start RustiDrive, open **Account**, enter the `api_id` and save. The app
   checks the pair with Telegram (`API_ID_INVALID` means the pair is wrong).
2. Choose one of:
   - **Phone code**: enter your phone number in international format, then the
     login code Telegram sends you (in the Telegram app, not by SMS if you have
     an active session).
   - **QR code**: the app shows a QR token; scan it with Telegram on another
     device (Settings, Devices, Link Desktop Device). The QR flow refreshes the
     token until it is accepted or you stop it.
3. If the account has two-step verification, enter the cloud password when
   prompted.
4. Once signed in, RustiDrive looks for a private channel whose title matches
   the configured **channel title** (default `RustiDrive`) and creates it if
   there is none. The channel is created as a private supergroup; do not add
   other members and do not make it public.

## 4. Verified limits

These are Telegram's limits, enforced by the server, plus the part sizes RustiDrive
chooses to stay within them. RustiDrive never claims unlimited storage.

| Item | Value | Source / note |
|---|---|---|
| Bytes per `upload.saveBigFilePart` / `upload.getFile` chunk | 512 KiB | Telegram API |
| Maximum file size, standard account | 2000 MiB | Telegram |
| Maximum file size, Premium account | 4000 MiB | Telegram |
| Practical maximum parts per file | 4000 | Above this the server returns `FILE_PARTS_INVALID` |
| Default storage part size in RustiDrive | 1900 MiB (3904 chunks) | Safely below the 4000-chunk ceiling; configurable in settings |
| Smallest upload chunk granularity | 4 KiB | Telegram API |

Files larger than the part size are split into several parts; the manifest
records the order. A part that would exceed the account's limit is refused
before upload rather than after a long transfer. Account storage itself is not
documented as infinite by Telegram and RustiDrive does not promise a total
capacity; the app reports the size actually used.

## 5. Flood waits

Telegram rate-limits API calls. When a limit is hit, the server returns
`FLOOD_WAIT_<seconds>`. RustiDrive:

- parses the wait and pauses the affected operation for the stated time plus a
  second (capped at 180 seconds per retry),
- uses a shared flood gate per client so concurrent uploads do not each trigger
  their own wait, and
- applies exponential backoff (2 s, doubling, capped at 60 s) for other
  failures such as network drops.

Long flood waits show in the transfer queue as paused items. Repeatedly
restarting the app during a flood wait restarts the wait; let it finish.

## 6. Session revocation

The session file on disk grants full access to the Telegram account from the
point of view of Telegram, not only to RustiDrive's channel.

- To revoke RustiDrive and every other session except the current one, use
  **Account, Terminate other sessions** in the app. This calls
  `auth.resetAuthorizations`.
- To revoke a specific device, including this one: Telegram app, **Settings,
  Devices**, find "RustiDrive" (or the device name), and **Terminate session**.
  RustiDrive will then require a new login.
- If you lose a device, revoke its session from any other device first, then
  change the two-step verification password.

## 7. If the channel is deleted

Deleting the channel in Telegram deletes the messages that hold your files.
RustiDrive does not keep a second remote copy. What remains is whatever is in
the local cache and any files pinned for offline access; the metadata index will
still list files whose data no longer exists, and reads fail with a provider
"message not found" style error. On the next start, RustiDrive creates a new,
empty channel with the configured title and uploads to it from then on.

Recovery in that situation means re-uploading from copies you have elsewhere.
Treat the channel as the storage: back up irreplaceable files independently.

## 8. Honest notes

- Telegram is the transport, not a guarantee of unlimited or permanent storage.
  Account bans, channel deletion and Telegram policy changes can remove access
  to the data.
- Without the vault, Telegram can read your files. With the vault, it can still
  see sizes, counts and timing, and names unless name protection is on.
- Large uploads take time. A 1900 MiB part at 512 KiB per chunk is 3904
  sequential requests; the transfer engine keeps them resumable but not
  parallel within a part.
- Premium raises the per-file limit, not the per-account capacity that Telegram
  documents publicly. Check your account's actual limits before relying on a
  specific total.

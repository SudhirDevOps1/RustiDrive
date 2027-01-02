# Security

This document describes what RustiDrive protects, what it does not, and how the
cryptography is used. Read it before storing anything you cannot afford to lose.

## Threat model

| Threat | Status | Notes |
|---|---|---|
| Telegram (or anyone who obtains the stored data) reading file contents | **Protected** when the vault is enabled | Every file is encrypted on the device before upload; the provider stores only RDF1 ciphertext. Without the vault, contents are stored as-is. |
| Tampered, reordered or truncated chunks | **Protected** when the vault is enabled | Each chunk is authenticated with AAD bound to the header and chunk index; a modified chunk fails authentication and is not returned. |
| File names visible to the provider | **Protected** only when name protection is enabled | Off by default. When on, the remote index carries `$rd1$...` encrypted names plus an HMAC blind index. |
| Secrets appearing in logs or diagnostics | **Protected** | Every log line and diagnostics field passes through pattern-based redaction (api_hash, phone numbers, bearer tokens, 32+ hex strings, GitHub/OpenAI-style tokens). |
| Telegram `api_hash` exposure | **Mitigated** | Entered by the user, validated with Telegram, stored in plaintext in `settings.json` (same protection as the session file: owner-only directory permissions). Never bundled, never returned to the UI, stripped from settings exports, redacted from logs. It identifies the application, not the account; the session file is the more sensitive item |
| Telegram session theft from the local machine | **Mitigated** | The session file is written with owner-only permissions (0600 on Unix; the user's `%APPDATA%` ACL on Windows). Anyone who can read it can act as the account. |
| Malicious image files | **Mitigated** | Thumbnails are generated only for PNG, JPEG, GIF, WebP and BMP with strict dimension and allocation limits; nothing downloaded is executed. |
| A compromised or malware-infected machine | **Not protected** | While the vault is unlocked, the master key is in process memory and plaintext is in the cache and staging files. Malware on the machine can read both. |
| Lost or forgotten password | **Not recoverable** | There is no backdoor, no reset and no escrow. The master key exists only wrapped by the password. Files become unreadable. |
| Metadata: sizes, counts, timing | **Not protected** | Part sizes, number of parts, upload times and total usage are visible to Telegram regardless of settings. Chunk encryption does not hide sizes. |
| Deletion of the storage channel | **Not protected** | Deleting the channel in Telegram deletes the messages holding the data. RustiDrive has no copy other than the local cache. |
| Telegram account takeover via SMS or a leaked session | **Not protected** | Use two-step verification (2FA). RustiDrive supports 2FA and offers "terminate other sessions". |
| Forged update installer | **Mitigated, not eliminated** | Downloads are restricted to `https://github.com/<owner>/<repo>/releases/download/` and checked for an `MZ` header, but installers are not code-signed yet. |

## Cryptographic design

| Purpose | Construction | Parameters |
|---|---|---|
| Key derivation from password | Argon2id (v0x13), then HKDF-SHA256 | m = 64 MiB (65 536 KiB), t = 3, p = 1; 16-byte random salt; password normalised to NFC; HKDF info `rustidrive/wrap/v1`, expand `wrapping-key` |
| Master key | 32 random bytes | Generated once per vault; never stored in plaintext |
| Master key at rest | AES-256-GCM wrap | 12-byte random nonce; AAD = master key id (domain-tagged SHA-256 of the key) so a wrapped key cannot be swapped between vaults |
| File content | XChaCha20-Poly1305, 1 MiB chunks (default) | 24-byte random nonce per chunk; AAD = SHA-256(header) ‖ chunk index (u32 BE) |
| Per-file key | HKDF-SHA256(master, salt = file_id, info `rustidrive/file/v1`) | `file_id` is 16 random bytes in the header |
| File names (optional) | AES-256-GCM, 12-byte nonce | AAD `rustidrive/name/v1`; stored as `$rd1$<base64(nonce‖ct‖tag)>` |
| Name blind index (optional) | HMAC-SHA256 | Lets duplicate detection work without decrypting names |
| Cache encryption (optional) | Same RDF1 chunk format | With a separate cache key stored in `cache.key` |

Minimum password length is 8 characters. Wrong passwords and tampered vault
files both yield `WrongPassword`; the two cases are not distinguished.

Full byte layout and key hierarchy: [ENCRYPTION.md](ENCRYPTION.md).

## Session handling

- The Telegram session (auth key and DC state) is stored in
  `telegram-session.json` in the data directory
  (`%APPDATA%\RustiDrive`).
- On Unix the session file is created with mode `0600` and the directories
  with `0700` (best effort; never fatal). On Windows it inherits the user
  profile ACL.
- The session file is excluded from diagnostics exports and its path is
  redacted from logs.
- Logout deletes the local session. "Terminate other sessions" in the app
  calls Telegram to revoke every other authorization for the account.
- The session is never uploaded or synced to the storage channel.

## Logging and redaction

- Nothing in RustiDrive logs a secret by design, but error strings from third-
  party libraries can embed one, so **every** line reaching a log file or a
  diagnostics export goes through `rustidrive_app_core::redact`.
- Redacted shapes: `api_hash` followed by 32 hex characters; `phone` followed by
  an international number; `Bearer ...`; any 32+ character hex string (session
  keys, file references); `gh?_`, `github_pat_`, `sk-` prefixed tokens.
- `SecretString` is a newtype whose `Debug` and `Display` never reveal its value.
- Log files are created with owner-only permissions.

## Reporting policy

If you believe you have found a vulnerability, please report it privately to the
maintainers through the GitHub security advisory feature ("Report a
vulnerability") on the project repository. Do not open a public issue.

- Include the version (`app_info` in the app, or the release tag) and a
  reproducible description.
- You will get an acknowledgement within a few days. Fixes are released through
  the normal release process; the reporter is credited in the release notes
  unless they prefer otherwise.
- Please do not test against other people's accounts or channels.

## Dependency policy

- Dependencies are declared once in `[workspace.dependencies]` and inherited by
  the crates. Keep the graph small; each dependency is part of the attack
  surface of a program that holds a master key.
- Cryptography is limited to the RustCrypto crates `argon2`, `chacha20poly1305`,
  `aes-gcm`, `hkdf`, `hmac`, `sha2` plus `rand` and `zeroize`. New primitives
  need a written rationale in the pull request.
- `grammers` is the only Telegram dependency and is confined to
  `telegram-provider`. No TDLib, no C FFI for Telegram.
- `rusqlite` is bundled (SQLite compiled from source in the build) so the
  library version is pinned by the lock file.
- HTTP uses `reqwest` with `rustls`; no native TLS stack.
- The updater only talks to `api.github.com` and downloads only from the
  repository's own `releases/download/` URL prefix over HTTPS.
- Keep `Cargo.lock` committed and update dependencies in dedicated pull
  requests so they are easy to review and revert.

## Known gaps in this build

These were found in the code review of 2027-01-02 and are open on purpose (tracked in the
roadmap). None of them weakens the encryption of uploaded files.

- **Installer authenticity.** The installer is not code-signed. The updater only accepts
  downloads from this repository's own `releases/download/` URLs over HTTPS and checks the PE
  header and size, but it cannot verify a publisher signature. Treat a SmartScreen warning as
  expected until signing is in place.
- **Name encryption is not active.** Files are encrypted before upload; file and folder names
  in the local index and in the sync index are not. The corresponding setting is disabled.
- **Session file on removable drives.** The Telegram session file is protected by your Windows
  user profile's permissions. If you point `RUSTIDRIVE_HOME` at a shared or removable folder,
  the folder's own permissions apply to that file as well.
- **Plaintext copies while editing.** Files opened for editing through the drive letter are
  staged as plaintext in the cache folder until they are uploaded and the handle is closed.
- **Resumed uploads.** If a local file changes while an interrupted upload is being resumed,
  the resume does not detect it. Re-upload the file after changing it.


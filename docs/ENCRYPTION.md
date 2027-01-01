# Encryption format

This is the specification of the RustiDrive vault and the RDF1 encrypted file
format, as implemented in `crates/encryption`. If you write a compatible
decoder, treat this document and `format.rs` as the source of truth and test
against the vectors the unit tests produce.

## Properties

- Client-side only. The master key is derived from the password on your device
  and never leaves it.
- Authenticated. Any modification of the header or of any chunk is detected
  when that chunk is read.
- Randomised. Every chunk gets a fresh 24-byte nonce; every file gets a fresh
  `file_id`; encrypting the same file twice gives different ciphertext.
- Ranged. Any byte range can be decrypted by reading only the chunks that
  cover it.

## Vault document (`vault.json`)

```json
{
  "v": 1,
  "keyId": "<hex prefix of SHA-256(master key)>",
  "kdf": {
    "algo": "argon2id",
    "mCostKib": 65536,
    "tCost": 3,
    "pCost": 1,
    "salt": "<base64, 16 bytes>"
  },
  "nonce": "<base64, 12 bytes>",
  "wrapped": "<base64, 32-byte master key + 16-byte GCM tag>",
  "createdAt": "<RFC 3339>",
  "updatedAt": "<RFC 3339>"
}
```

| Field | Meaning |
|---|---|
| `v` | Vault document version; only `1` is accepted |
| `keyId` | `hex(SHA-256("rustidrive/key-id/v1" ‖ master key)[0..12])`; a non-secret identifier used as AAD when wrapping so a wrapped key cannot be swapped in from another vault |
| `kdf` | Argon2id parameters; stored so they can be raised later without invalidating old vaults |
| `nonce`, `wrapped` | AES-256-GCM output of the master key under the wrapping key |

## Key hierarchy

```
password (NFC normalised)
   |
   | Argon2id(m=64 MiB, t=3, p=1, salt=kdf.salt) -> 32 bytes
   | HKDF-SHA256(salt=b"rustidrive/wrap/v1", info=b"wrapping-key")
   v
wrapping key (KEK)  ---- AES-256-GCM ---->  master key (32 random bytes)
                                               |
                       +-----------------------+-----------------------+
                       | HKDF salt=b"seal"     | HKDF salt=b"blind"    | HKDF salt=file_id
                       | info=rustidrive/names/v1                  | info=rustidrive/file/v1
                       v                       v                       v
                 name seal key            name blind-index key      per-file key
```

- `MasterKey::subkey(purpose, salt)` is HKDF-SHA256 with the master key as IKM.
- File keys are derived per file from the 16-byte `file_id` in the header, so
  there is no per-file key storage and no nonce reuse across files.
- The name keys exist only when name protection is used.

## File format: RDF1, version 1

```
+--------+---------+---------------------+----------+-------------------------------+
| offset | size    | field               | encoding  | notes                         |
+--------+---------+---------------------+----------+-------------------------------+
| 0      | 4       | magic "RDF1"        | ASCII     |                               |
| 4      | 1       | format version      | u8        | = 1                           |
| 5      | 4       | chunk_size          | u32 BE    | 64 KiB..=8 MiB; default 1 MiB |
| 9      | 8       | plaintext_len       | u64 BE    |                               |
| 17     | 16      | file_id             | raw       | random; HKDF salt             |
+--------+---------+---------------------+----------+-------------------------------+
| 33     | ...     | chunk 0             |           | nonce(24) | ct | tag(16)     |
|        | ...     | chunk 1             |           | nonce(24) | ct | tag(16)     |
|        | ...     | ...                 |           |                               |
+--------+---------+---------------------+----------+-------------------------------+
```

- Header length is **33 bytes**.
- Chunk `i` holds plaintext bytes `[i * chunk_size, min((i + 1) * chunk_size, plaintext_len))`.
  The number of chunks is `ceil(plaintext_len / chunk_size)`; an empty file has
  no chunks and consists of the header only.
- Each chunk is stored as `nonce (24) || ciphertext (same length as plaintext) || tag (16)`.
- Ciphertext length is therefore `33 + n * 40 + plaintext_len`.
- Cipher: XChaCha20-Poly1305 with the per-file key and a random 24-byte nonce.
- Associated data for chunk `i`: `SHA-256(header_33_bytes) || i (u32 BE)`.
  Consequences: changing the chunk size, length or `file_id` breaks every
  chunk; chunks cannot be reordered; chunks cannot be moved between files.
- `chunk_size` must be within 64 KiB to 8 MiB inclusive. It need not be a power
  of two; readers must honour the value in the header.
- A reader must reject: a bad magic, a version other than 1, a `chunk_size`
  outside the range, a total length that does not match the formula, and any
  chunk whose tag fails to verify. Nothing is returned for a chunk that fails.

## Name encryption

When `protect_names` is enabled, each node's display name in the remote index
snapshot is replaced by an encrypted form and the plaintext name is kept only
in the local database:

- Format: `$rd1$<base64(nonce(12) || ciphertext || tag(16))>`. Values without
  the `$rd1$` prefix are treated as plaintext.
- Cipher: AES-256-GCM with the name seal key; AAD `rustidrive/name/v1`. A fresh
  nonce is used per encryption, so the same name encrypts differently each time.
- Blind index: `HMAC-SHA256(blind_index_key, "rustidrive/name-blind/v1" || lowercase(name))`.
  The index is deterministic and case-insensitive, so duplicate-name detection
  and search-by-exact-name still work on the provider side without revealing
  the name. It does leak equality of names (two files with the same name have
  the same blind index) and allows a confirmation attack against guessed names.

## Cache encryption

With `encrypted_cache` enabled, cached copies are written in the same RDF1
format using a separate random cache key stored in `cache.key` in the data
directory. The cache key is not derived from the password, so cached files stay
readable while the vault is locked. Integrity is checked with BLAKE3 on read
and corrupt entries are evicted. Staging files (open-for-edit working copies)
are **not** encrypted.

## Password change

Changing the password is a re-wrap only:

1. The current master key is unwrapped with the old password.
2. A fresh salt and nonce are generated and the **same** master key is wrapped
   with the new password.
3. `vault.json` is replaced atomically; `createdAt` is preserved.

No file is re-encrypted, nothing is uploaded, and other devices are unaffected:
they re-wrap their own copy of the vault when the user changes the password
there. Changing the password does **not** revoke a copy of the old vault or
the old password that someone may already have.

## Recovery

There is no backdoor, no recovery key and no escrow. The master key exists only
as the AES-GCM-wrapped blob in `vault.json`. Losing the password means every
encrypted file, and every encrypted name, becomes permanently unreadable.

- Keep a backup of the password in a password manager.
- `vault.json` alone is useless without the password; a backup of it is still
  useful because it lets you restore the vault on a new machine after entering
  the password.
- Without the vault, the data on Telegram remains ciphertext; deleting the app
  or the channel does not change that.

## Versioning and upgrades

- Vault document: `v` is checked on load; anything other than `1` is refused
  with `UnsupportedVersion`. A future version would ship with a migration that
  re-wraps the master key into the new layout.
- File format: identified by the `RDF1` magic and the version byte. Readers
  refuse unknown versions rather than guessing. A future format would use a new
  version byte or a new magic; old files would remain readable and re-encrypted
  on next write.
- KDF parameters: stored per vault. If the defaults are raised, existing
  vaults keep their recorded parameters until the password is next changed,
  at which point the new defaults are written.
- `chunk_size`: recorded per file, so changing the default does not affect
  existing files.

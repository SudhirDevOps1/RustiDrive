//! # rustidrive-encryption
//!
//! Client-side authenticated encryption for RustiDrive. See `docs/ENCRYPTION.md` for the
//! full specification and threat model. Summary:
//!
//! * **Master key**: 32 random bytes, generated once per vault.
//! * **Password → wrapping key**: Argon2id (64 MiB, t=3, p=1) → HKDF-SHA256.
//! * **Wrapping**: the master key is encrypted with AES-256-GCM and stored in `vault.json`.
//! * **Files**: XChaCha20-Poly1305, chunked (default 1 MiB). Each chunk has a fresh random
//!   24-byte nonce and authenticates the file header hash and the chunk index as associated
//!   data, so chunks cannot be reordered, truncated or moved between files undetected.
//! * **Names**: optional AES-256-GCM encrypted file names with an HMAC blind index for
//!   duplicate detection.
//!
//! Every decrypt operation verifies the tag **before** returning any plaintext.

pub mod format;
pub mod keys;
pub mod names;
pub mod stream;

pub use format::{Header, HEADER_LEN, MAGIC};
pub use keys::{MasterKey, Vault, VaultError};
pub use names::NameKey;
pub use stream::{DecryptingReader, EncryptingReader, EncryptingWriter};

/// Convenience alias.
pub type Result<T, E = VaultError> = std::result::Result<T, E>;

//! Vault: master key generation, Argon2id password derivation and AES-256-GCM wrapping.

use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use hkdf::Hkdf;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const ARGON2_M_COST_KIB: u32 = 65_536; // 64 MiB
pub const ARGON2_T_COST: u32 = 3;
pub const ARGON2_P_COST: u32 = 1;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("wrong password or corrupted vault")]
    WrongPassword,
    #[error("vault file is malformed: {0}")]
    Malformed(String),
    #[error("unsupported vault version {0}")]
    UnsupportedVersion(u8),
    #[error("password must be at least {MIN_PASSWORD_LEN} characters")]
    PasswordTooShort,
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("io error: {0}")]
    Io(String),
}

pub const MIN_PASSWORD_LEN: usize = 8;

impl From<std::io::Error> for VaultError {
    fn from(e: std::io::Error) -> Self {
        VaultError::Io(e.to_string())
    }
}

/// 32-byte master key. Zeroised on drop and never printed.
#[derive(Clone)]
pub struct MasterKey([u8; 32]);

impl ZeroizeOnDrop for MasterKey {}
impl Drop for MasterKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}
impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey([REDACTED])")
    }
}

impl MasterKey {
    pub fn generate() -> Self {
        let mut k = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut k);
        MasterKey(k)
    }

    pub fn from_bytes(k: [u8; 32]) -> Self {
        MasterKey(k)
    }

    /// Expose the raw bytes (needed by the AEAD). Callers must not log or persist the result.
    pub fn expose(&self) -> &[u8; 32] {
        &self.0
    }

    /// Stable, non-secret identifier of the key (truncated SHA-256 with a domain tag).
    pub fn id(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"rustidrive/key-id/v1");
        h.update(self.0);
        hex::encode(&h.finalize()[..12])
    }

    /// Derives a subkey for a purpose (HKDF-SHA256, 32 bytes).
    pub fn subkey(&self, purpose: &[u8], salt: &[u8]) -> [u8; 32] {
        let hk = Hkdf::<Sha256>::new(Some(salt), &self.0);
        let mut okm = [0u8; 32];
        hk.expand(purpose, &mut okm).expect("32 bytes is a valid HKDF output length");
        okm
    }
}

/// On-disk vault document (`vault.json`). Contains only the *wrapped* master key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Vault {
    pub v: u8,
    pub key_id: String,
    pub kdf: KdfParams,
    pub nonce: String,
    pub wrapped: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub algo: String,
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub salt: String,
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// Derives the wrapping key from a password. Normalises to NFC so the same password typed on
/// different keyboards yields the same key.
pub fn derive_wrapping_key(password: &str, params: &KdfParams) -> Result<[u8; 32], VaultError> {
    let salt = b64().decode(&params.salt).map_err(|_| VaultError::Malformed("salt is not base64".into()))?;
    if params.algo != "argon2id" {
        return Err(VaultError::Malformed(format!("unknown kdf {}", params.algo)));
    }
    // Parameters come from the vault file: a tampered file must not force a huge allocation
    // or an endless derivation. The shipped values (64 MiB, t=3, p=1) sit far inside these bounds.
    if params.m_cost_kib > 1_048_576 || params.t_cost > 16 || params.p_cost > 4 || params.m_cost_kib < 1024 || params.t_cost == 0 || params.p_cost == 0 {
        return Err(VaultError::Malformed("argon2 parameters out of range".into()));
    }
    let params = Params::new(params.m_cost_kib, params.t_cost, params.p_cost, Some(32))
        .map_err(|e| VaultError::Malformed(format!("argon2 params: {e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut ikm = [0u8; 32];
    let normalized: String = password.nfc().collect();
    argon.hash_password_into(normalized.as_bytes(), &salt, &mut ikm).map_err(|e| VaultError::Crypto(e.to_string()))?;
    let hk = Hkdf::<Sha256>::new(Some(b"rustidrive/wrap/v1"), &ikm);
    let mut okm = [0u8; 32];
    hk.expand(b"wrapping-key", &mut okm).expect("valid length");
    ikm.zeroize();
    Ok(okm)
}

impl Vault {
    /// Creates a new vault with a fresh master key and returns `(vault document, master key)`.
    pub fn create(password: &str) -> Result<(Vault, MasterKey), VaultError> {
        if password.chars().count() < MIN_PASSWORD_LEN {
            return Err(VaultError::PasswordTooShort);
        }
        let master = MasterKey::generate();
        let vault = Self::wrap_master(&master, password)?;
        Ok((vault, master))
    }

    fn wrap_master(master: &MasterKey, password: &str) -> Result<Vault, VaultError> {
        if password.chars().count() < MIN_PASSWORD_LEN {
            return Err(VaultError::PasswordTooShort);
        }
        let mut salt = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut salt);
        let kdf = KdfParams {
            algo: "argon2id".into(),
            m_cost_kib: ARGON2_M_COST_KIB,
            t_cost: ARGON2_T_COST,
            p_cost: ARGON2_P_COST,
            salt: b64().encode(salt),
        };
        let kek = derive_wrapping_key(password, &kdf)?;
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let cipher = Aes256Gcm::new_from_slice(&kek).map_err(|e| VaultError::Crypto(e.to_string()))?;
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: master.expose(), aad: master.id().as_bytes() })
            .map_err(|e| VaultError::Crypto(e.to_string()))?;
        let now = chrono::Utc::now().to_rfc3339();
        Ok(Vault { v: 1, key_id: master.id(), kdf, nonce: b64().encode(nonce), wrapped: b64().encode(ct), created_at: now.clone(), updated_at: now })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("vault serializes")
    }

    pub fn from_json(s: &str) -> Result<Self, VaultError> {
        let v: Vault = serde_json::from_str(s).map_err(|e| VaultError::Malformed(e.to_string()))?;
        if v.v != 1 {
            return Err(VaultError::UnsupportedVersion(v.v));
        }
        Ok(v)
    }

    pub fn load(path: &Path) -> Result<Option<Self>, VaultError> {
        match std::fs::read_to_string(path) {
            Ok(s) => Ok(Some(Self::from_json(&s)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes the vault document atomically with owner-only permissions.
    pub fn save(&self, path: &Path) -> Result<(), VaultError> {
        rustidrive_app_core::paths::atomic_write(path, self.to_json().as_bytes()).map_err(|e| VaultError::Io(e.to_string()))
    }

    /// Unwraps the master key. Fails with [`VaultError::WrongPassword`] on a bad password or
    /// any tampering with the wrapped key.
    pub fn unlock(&self, password: &str) -> Result<MasterKey, VaultError> {
        let kek = derive_wrapping_key(password, &self.kdf)?;
        let nonce = b64().decode(&self.nonce).map_err(|_| VaultError::Malformed("nonce".into()))?;
        let ct = b64().decode(&self.wrapped).map_err(|_| VaultError::Malformed("wrapped key".into()))?;
        if nonce.len() != 12 {
            return Err(VaultError::Malformed("nonce length".into()));
        }
        let cipher = Aes256Gcm::new_from_slice(&kek).map_err(|e| VaultError::Crypto(e.to_string()))?;
        let pt = cipher
            .decrypt(Nonce::from_slice(&nonce), Payload { msg: &ct, aad: self.key_id.as_bytes() })
            .map_err(|_| VaultError::WrongPassword)?;
        if pt.len() != 32 {
            return Err(VaultError::Malformed("wrapped key length".into()));
        }
        let mut k = [0u8; 32];
        k.copy_from_slice(&pt);
        let master = MasterKey(k);
        if master.id() != self.key_id {
            return Err(VaultError::WrongPassword);
        }
        Ok(master)
    }

    /// Re-wraps the same master key with a new password. Old files stay readable.
    pub fn change_password(&self, old: &str, new: &str) -> Result<Vault, VaultError> {
        let master = self.unlock(old)?;
        let mut v = Self::wrap_master(&master, new)?;
        v.created_at = self.created_at.clone();
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn create_unlock_roundtrip() {
        let (v, k) = Vault::create("correct horse battery").unwrap();
        let k2 = v.unlock("correct horse battery").unwrap();
        assert_eq!(k.expose(), k2.expose());
        assert_eq!(v.key_id, k.id());
    }

    #[test]
    fn wrong_password_is_rejected() {
        let (v, _) = Vault::create("correct horse battery").unwrap();
        assert!(matches!(v.unlock("wrong password"), Err(VaultError::WrongPassword)));
    }

    #[test]
    fn short_passwords_are_refused() {
        assert!(matches!(Vault::create("short"), Err(VaultError::PasswordTooShort)));
    }

    #[test]
    fn tampered_wrapped_key_is_rejected() {
        let (mut v, _) = Vault::create("correct horse battery").unwrap();
        let mut ct = b64().decode(&v.wrapped).unwrap();
        ct[0] ^= 0x01;
        v.wrapped = b64().encode(ct);
        assert!(matches!(v.unlock("correct horse battery"), Err(VaultError::WrongPassword)));
    }

    #[test]
    fn change_password_keeps_master_key() {
        let (v, k) = Vault::create("correct horse battery").unwrap();
        let v2 = v.change_password("correct horse battery", "a new strong password").unwrap();
        let k2 = v2.unlock("a new strong password").unwrap();
        assert_eq!(k.expose(), k2.expose());
        assert!(v2.unlock("correct horse battery").is_err());
    }

    #[test]
    fn master_key_never_prints() {
        let k = MasterKey::generate();
        let dbg = format!("{k:?}");
        assert!(dbg.contains("REDACTED"), "{dbg}");
        // The raw key (hex or base64) must never appear.
        assert!(!dbg.chars().any(|c| c.is_ascii_digit()));
        assert_ne!(dbg.to_lowercase(), k.expose().iter().map(|b| format!("{b:02x}")).collect::<String>());
    }

    #[test]
    fn vault_file_roundtrip_and_missing() {
        let d = tmp();
        let p = d.path().join("vault.json");
        assert!(Vault::load(&p).unwrap().is_none());
        let (v, _) = Vault::create("correct horse battery").unwrap();
        v.save(&p).unwrap();
        assert_eq!(Vault::load(&p).unwrap().unwrap(), v);
    }

    #[test]
    fn salt_is_unique_per_vault() {
        let (a, _) = Vault::create("correct horse battery").unwrap();
        let (b, _) = Vault::create("correct horse battery").unwrap();
        assert_ne!(a.kdf.salt, b.kdf.salt);
        assert_ne!(a.nonce, b.nonce);
    }
}

//! Encrypted file names (privacy mode).
//!
//! Names are sealed with AES-256-GCM under `HKDF(master, "rustidrive/names/v1")`. Each encrypted
//! name embeds a fresh random nonce so equal names do not produce equal ciphertexts. A
//! deterministic HMAC "blind index" of the lowercased name is stored alongside so duplicate
//! detection and case-insensitive lookups still work without decrypting.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use unicode_normalization::UnicodeNormalization;
use rand::RngCore;
use sha2::Sha256;
use thiserror::Error;

use crate::keys::MasterKey;

pub const ENC_PREFIX: &str = "$rd1$";

#[derive(Debug, Error)]
pub enum NameError {
    #[error("value is not an encrypted name")]
    NotEncrypted,
    #[error("encrypted name failed authentication")]
    Authentication,
    #[error("encrypted name is malformed")]
    Malformed,
    #[error("name is too long (max 255 bytes)")]
    TooLong,
}

#[derive(Clone)]
pub struct NameKey {
    seal: [u8; 32],
    blind: [u8; 32],
}

impl std::fmt::Debug for NameKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NameKey([REDACTED])")
    }
}

impl NameKey {
    pub fn from_master(master: &MasterKey) -> Self {
        Self {
            seal: master.subkey(b"rustidrive/names/v1", b"seal"),
            blind: master.subkey(b"rustidrive/names/v1", b"blind"),
        }
    }

    pub fn is_encrypted(s: &str) -> bool {
        s.starts_with(ENC_PREFIX)
    }

    /// Encrypts a name. Output: `$rd1$<base64(nonce||ct||tag)>`.
    pub fn encrypt(&self, name: &str) -> Result<String, NameError> {
        if name.len() > 255 {
            return Err(NameError::TooLong);
        }
        let cipher = Aes256Gcm::new_from_slice(&self.seal).expect("32-byte key");
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let ct = cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: name.as_bytes(), aad: b"rustidrive/name/v1" }).map_err(|_| NameError::Malformed)?;
        let mut blob = Vec::with_capacity(12 + ct.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        Ok(format!("{ENC_PREFIX}{}", b64().encode(blob)))
    }

    pub fn decrypt(&self, value: &str) -> Result<String, NameError> {
        let body = value.strip_prefix(ENC_PREFIX).ok_or(NameError::NotEncrypted)?;
        let blob = b64().decode(body).map_err(|_| NameError::Malformed)?;
        if blob.len() < 12 + 16 {
            return Err(NameError::Malformed);
        }
        let cipher = Aes256Gcm::new_from_slice(&self.seal).expect("32-byte key");
        let pt = cipher.decrypt(Nonce::from_slice(&blob[..12]), Payload { msg: &blob[12..], aad: b"rustidrive/name/v1" }).map_err(|_| NameError::Authentication)?;
        String::from_utf8(pt).map_err(|_| NameError::Malformed)
    }

    /// Deterministic index of a *plaintext* name (NFC, lowercased) for duplicate detection.
    /// Reveals only whether two names are equal, never the name itself.
    pub fn blind_index(&self, plain_name: &str) -> String {
        let normalized: String = plain_name.nfc().flat_map(|c| c.to_lowercase()).collect();
        let mut mac = <Hmac::<Sha256> as Mac>::new_from_slice(&self.blind).expect("hmac accepts any key length");
        mac.update(b"rustidrive/name-blind/v1");
        mac.update(normalized.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let master = MasterKey::generate();
        let k = NameKey::from_master(&master);
        let e = k.encrypt("Tax Returns 2026.pdf").unwrap();
        assert!(e.starts_with(ENC_PREFIX));
        assert!(!e.contains("Tax"));
        assert_eq!(k.decrypt(&e).unwrap(), "Tax Returns 2026.pdf");
    }

    #[test]
    fn equal_names_differ_in_ciphertext() {
        let master = MasterKey::generate();
        let k = NameKey::from_master(&master);
        assert_ne!(k.encrypt("same.txt").unwrap(), k.encrypt("same.txt").unwrap());
    }

    #[test]
    fn wrong_key_and_tampering_fail() {
        let a = NameKey::from_master(&MasterKey::generate());
        let b = NameKey::from_master(&MasterKey::generate());
        let e = a.encrypt("secret.txt").unwrap();
        assert!(matches!(b.decrypt(&e), Err(NameError::Authentication)));
        let mut t = e.clone();
        t.pop();
        t.push('A');
        assert!(b.decrypt(&t).is_err());
        assert!(matches!(a.decrypt("plain"), Err(NameError::NotEncrypted)));
    }

    #[test]
    fn blind_index_is_deterministic_and_case_insensitive() {
        let k = NameKey::from_master(&MasterKey::generate());
        assert_eq!(k.blind_index("Report.PDF"), k.blind_index("report.pdf"));
        assert_ne!(k.blind_index("a"), k.blind_index("b"));
        let other = NameKey::from_master(&MasterKey::generate());
        assert_ne!(k.blind_index("a"), other.blind_index("a"));
    }
}

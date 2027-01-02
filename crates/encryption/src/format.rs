//! Versioned on-disk encryption format (RDF1).
//!
//! ```text
//! offset  size  field
//! 0       4     magic "RDF1"
//! 4       1     format version (= 1)
//! 5       4     chunk_size (u32 BE, 64 KiB..=8 MiB, power of two not required)
//! 9       8     plaintext_len (u64 BE)
//! 17      16    file_id (random, per file; also the HKDF salt for the file key)
//! 33      ...   chunks: [nonce(24) || ciphertext || tag(16)]*
//! ```
//!
//! Every chunk's associated data is `SHA-256(header) || chunk_index(u32 BE)`. The header
//! therefore cannot be altered (different chunk size, length or file id) without breaking
//! authentication of every chunk, and chunks cannot be reordered or swapped across files.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::RngCore;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::keys::MasterKey;

pub const MAGIC: &[u8; 4] = b"RDF1";
pub const VERSION: u8 = 1;
pub const HEADER_LEN: usize = 33;
pub const TAG_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub const MIN_CHUNK: u32 = 64 * 1024;
pub const MAX_CHUNK: u32 = 8 * 1024 * 1024;
pub const DEFAULT_CHUNK: u32 = 1024 * 1024;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("not a RustiDrive encrypted file")]
    BadMagic,
    #[error("unsupported encryption format version {0}")]
    UnsupportedVersion(u8),
    #[error("encrypted file is truncated or malformed: {0}")]
    Malformed(&'static str),
    #[error("authentication failed: the encrypted data was modified or the key is wrong")]
    Authentication,
    #[error("chunk index {0} is out of range")]
    ChunkOutOfRange(u32),
    #[error("io error: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub chunk_size: u32,
    pub plaintext_len: u64,
    pub file_id: [u8; 16],
}

impl Header {
    pub fn new(chunk_size: u32, plaintext_len: u64) -> Self {
        let mut file_id = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut file_id);
        Self { chunk_size: chunk_size.clamp(MIN_CHUNK, MAX_CHUNK), plaintext_len, file_id }
    }

    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0..4].copy_from_slice(MAGIC);
        out[4] = VERSION;
        out[5..9].copy_from_slice(&self.chunk_size.to_be_bytes());
        out[9..17].copy_from_slice(&self.plaintext_len.to_be_bytes());
        out[17..33].copy_from_slice(&self.file_id);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < HEADER_LEN {
            return Err(FormatError::Malformed("header too short"));
        }
        if &bytes[0..4] != MAGIC {
            return Err(FormatError::BadMagic);
        }
        if bytes[4] != VERSION {
            return Err(FormatError::UnsupportedVersion(bytes[4]));
        }
        let chunk_size = u32::from_be_bytes(bytes[5..9].try_into().unwrap());
        if !(MIN_CHUNK..=MAX_CHUNK).contains(&chunk_size) {
            return Err(FormatError::Malformed("chunk size out of range"));
        }
        let plaintext_len = u64::from_be_bytes(bytes[9..17].try_into().unwrap());
        let mut file_id = [0u8; 16];
        file_id.copy_from_slice(&bytes[17..33]);
        Ok(Self { chunk_size, plaintext_len, file_id })
    }

    pub fn chunk_count(&self) -> u64 {
        if self.plaintext_len == 0 {
            0
        } else {
            self.plaintext_len.div_ceil(self.chunk_size as u64)
        }
    }

    /// Length of the plaintext stored in `chunk`.
    pub fn chunk_plain_len(&self, chunk: u32) -> u64 {
        let n = self.chunk_count();
        if chunk as u64 + 1 >= n {
            self.plaintext_len - (n.saturating_sub(1)) * self.chunk_size as u64
        } else {
            self.chunk_size as u64
        }
    }

    /// Total ciphertext length (header + nonces + tags + data).
    pub fn ciphertext_len(&self) -> u64 {
        HEADER_LEN as u64 + self.chunk_count() * (NONCE_LEN + TAG_LEN) as u64 + self.plaintext_len
    }

    /// Associated data bound to each chunk.
    pub fn aad(&self, chunk_index: u32) -> Vec<u8> {
        let mut aad = Sha256::digest(self.encode()).to_vec();
        aad.extend_from_slice(&chunk_index.to_be_bytes());
        aad
    }
}

/// Per-file key: HKDF-SHA256(master, salt = file_id, info = "rustidrive/file/v1").
pub fn file_key(master: &MasterKey, file_id: &[u8; 16]) -> [u8; 32] {
    master.subkey(b"rustidrive/file/v1", file_id)
}

/// Encrypts one chunk. Output: `nonce(24) || ciphertext || tag(16)`.
pub fn encrypt_chunk(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, FormatError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce);
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: plaintext, aad }).map_err(|_| FormatError::Io("seal failed".into()))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Decrypts and authenticates one chunk. Nothing is returned unless the tag verifies.
pub fn decrypt_chunk(key: &[u8; 32], aad: &[u8], framed: &[u8]) -> Result<Vec<u8>, FormatError> {
    if framed.len() < NONCE_LEN + TAG_LEN {
        return Err(FormatError::Malformed("chunk too short"));
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher.decrypt(XNonce::from_slice(&framed[..NONCE_LEN]), Payload { msg: &framed[NONCE_LEN..], aad }).map_err(|_| FormatError::Authentication)
}

/// Convenience: derives the file key and encrypts an entire small byte slice in memory.
pub fn encrypt_bytes(master: &MasterKey, chunk_size: u32, plaintext: &[u8]) -> Result<(Header, Vec<u8>), FormatError> {
    let header = Header::new(chunk_size, plaintext.len() as u64);
    let key = file_key(master, &header.file_id);
    let mut out = header.encode().to_vec();
    for (i, block) in plaintext.chunks(header.chunk_size as usize).enumerate() {
        out.extend(encrypt_chunk(&key, &header.aad(i as u32), block)?);
    }
    Ok((header, out))
}

/// Convenience: decrypts an entire small encrypted byte slice held in memory.
pub fn decrypt_bytes(master: &MasterKey, ciphertext: &[u8]) -> Result<Vec<u8>, FormatError> {
    let header = Header::decode(ciphertext)?;
    // The header is only authenticated through the chunk tags: never trust its length for an
    // allocation. The plaintext can never exceed the ciphertext minus the fixed overhead.
    let max_plain = (ciphertext.len() as u64).saturating_sub(HEADER_LEN as u64);
    if header.plaintext_len > max_plain {
        return Err(FormatError::Malformed("declared plaintext length exceeds the ciphertext".into()));
    }
    let key = file_key(master, &header.file_id);
    let mut out = Vec::with_capacity(header.plaintext_len as usize);
    let mut off = HEADER_LEN;
    for i in 0..header.chunk_count() {
        let plain = header.chunk_plain_len(i as u32) as usize;
        let frame_len = NONCE_LEN + plain + TAG_LEN;
        if off + frame_len > ciphertext.len() {
            return Err(FormatError::Malformed("truncated chunk"));
        }
        out.extend(decrypt_chunk(&key, &header.aad(i as u32), &ciphertext[off..off + frame_len])?);
        off += frame_len;
    }
    if off != ciphertext.len() {
        return Err(FormatError::Malformed("trailing data"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_roundtrip() {
        let h = Header::new(1024 * 1024, 5_000_000);
        let d = Header::decode(&h.encode()).unwrap();
        assert_eq!(h, d);
        assert_eq!(h.chunk_count(), 5);
        assert_eq!(h.chunk_plain_len(4), 5_000_000 - 4 * 1_048_576);
    }

    #[test]
    fn rejects_bad_magic_and_version() {
        let mut b = Header::new(1024, 1).encode();
        b[0] = b'X';
        assert!(matches!(Header::decode(&b), Err(FormatError::BadMagic)));
        b[0] = b'R';
        b[4] = 2;
        assert!(matches!(Header::decode(&b), Err(FormatError::UnsupportedVersion(2))));
    }

    #[test]
    fn chunk_size_is_clamped() {
        assert_eq!(Header::new(1, 0).chunk_size, MIN_CHUNK);
        assert_eq!(Header::new(u32::MAX, 0).chunk_size, MAX_CHUNK);
    }

    #[test]
    fn aad_differs_per_chunk_and_header() {
        let h = Header::new(1024, 10);
        assert_ne!(h.aad(0), h.aad(1));
        let mut h2 = h;
        h2.plaintext_len = 11;
        assert_ne!(h.aad(0), h2.aad(0));
    }

    #[test]
    fn empty_file_has_no_chunks() {
        let h = Header::new(1024, 0);
        assert_eq!(h.chunk_count(), 0);
        assert_eq!(h.ciphertext_len(), HEADER_LEN as u64);
    }

    #[test]
    fn ciphertext_len_matches_encrypt_bytes() {
        let master = MasterKey::generate();
        let (h, ct) = encrypt_bytes(&master, MIN_CHUNK, &vec![7u8; 200_000]).unwrap();
        assert_eq!(ct.len() as u64, h.ciphertext_len());
    }
}

#[cfg(test)]
mod hardening_tests {
    use super::*;

    #[test]
    fn absurd_declared_length_is_rejected_without_allocating() {
        let master = MasterKey::generate();
        let (_, ct) = encrypt_bytes(&master, MIN_CHUNK, b"hello").unwrap();
        let mut forged = ct.clone();
        // plaintext_len is bytes 9..17 of the header (big endian).
        forged[9..17].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(decrypt_bytes(&master, &forged).is_err());
        let mut empty = vec![0u8; HEADER_LEN];
        empty[..4].copy_from_slice(MAGIC);
        empty[4] = VERSION;
        empty[5..9].copy_from_slice(&MIN_CHUNK.to_be_bytes());
        empty[9..17].copy_from_slice(&(1u64 << 40).to_be_bytes());
        assert!(decrypt_bytes(&master, &empty).is_err());
    }
}

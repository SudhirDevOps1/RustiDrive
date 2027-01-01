//! Object manifests: the metadata that lets a file be reassembled from stored parts.

use rustidrive_app_core::{RustDriveError, Result};
use rustidrive_encryption::format::Header;
use rustidrive_encryption::MasterKey;
use serde::{Deserialize, Serialize};

use crate::provider::StoredPart;

/// One stored slice of an object's (possibly encrypted) byte stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartRef {
    pub index: u32,
    /// Byte offset of this part within the object's stored byte stream.
    pub offset: u64,
    /// Length in bytes of this part in the stored stream.
    pub len: u64,
    pub stored: StoredPart,
    /// Opaque provider resume state (only meaningful while an upload is in flight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectManifest {
    /// Plaintext size.
    pub size: u64,
    /// Whether the stored stream is an RDF1 encrypted stream.
    pub encrypted: bool,
    /// Encryption header (base64 of the 33-byte header) when encrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enc_header: Option<String>,
    pub parts: Vec<PartRef>,
}

impl ObjectManifest {
    pub fn stored_len(&self) -> u64 {
        self.parts.iter().map(|p| p.len).sum()
    }

    pub fn header(&self, master: &MasterKey) -> Result<Header> {
        let b64 = self.enc_header.as_ref().ok_or(RustDriveError::Crypto("manifest has no header".into()))?;
        let bytes: Vec<u8> = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64)
            .map_err(|e| RustDriveError::Crypto(format!("header: {e}")))?;
        Header::decode(&bytes).map_err(|e| RustDriveError::Crypto(e.to_string()))
    }

    /// Splits `total` stored bytes into parts of at most `part_size` bytes.
    pub fn plan_parts(total: u64, part_size: u64) -> Vec<(u32, u64, u64)> {
        let part_size = part_size.max(1);
        let mut out = Vec::new();
        let mut off = 0u64;
        let mut idx = 0u32;
        while off < total {
            let len = part_size.min(total - off);
            out.push((idx, off, len));
            off += len;
            idx += 1;
        }
        out
    }

    /// Maps a stored-stream byte range to the parts covering it.
    pub fn parts_for_range(&self, offset: u64, len: u64) -> Vec<(&PartRef, u64, u64)> {
        let mut out = Vec::new();
        let end = offset.saturating_add(len);
        for p in &self.parts {
            let p_start = p.offset;
            let p_end = p.offset + p.len;
            if p_end <= offset || p_start >= end {
                continue;
            }
            let lo = offset.max(p_start) - p_start;
            let hi = end.min(p_end) - p_start;
            out.push((p, lo, hi - lo));
        }
        out
    }

    /// Verifies structural consistency: contiguous parts, sizes sum to the stored length.
    pub fn validate(&self) -> Result<()> {
        let mut expected_off = 0u64;
        for (i, p) in self.parts.iter().enumerate() {
            if p.index as usize != i {
                return Err(RustDriveError::Integrity(format!("part index {} out of order", p.index)));
            }
            if p.offset != expected_off {
                return Err(RustDriveError::Integrity("parts are not contiguous".into()));
            }
            if p.len == 0 {
                return Err(RustDriveError::Integrity("empty part".into()));
            }
            expected_off += p.len;
        }
        if let Some(h) = &self.enc_header {
            let hdr = Header::decode(
                &base64::Engine::decode(&base64::engine::general_purpose::STANDARD, h).map_err(|e| RustDriveError::Integrity(format!("header: {e}")))?,
            )
            .map_err(|e| RustDriveError::Integrity(e.to_string()))?;
            if hdr.ciphertext_len() != expected_off {
                return Err(RustDriveError::Integrity(format!("stored length {} does not match header {}", expected_off, hdr.ciphertext_len())));
            }
        } else if self.encrypted {
            return Err(RustDriveError::Integrity("encrypted manifest lacks a header".into()));
        } else if self.size != expected_off {
            return Err(RustDriveError::Integrity("plain object size does not match parts".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(i: u32, off: u64, len: u64) -> PartRef {
        PartRef { index: i, offset: off, len, stored: StoredPart { provider: "memory".into(), id: i.to_string(), ..Default::default() }, resume: None }
    }

    #[test]
    fn plans_parts_within_limit() {
        let plan = ObjectManifest::plan_parts(10, 4);
        assert_eq!(plan, vec![(0, 0, 4), (1, 4, 4), (2, 8, 2)]);
        assert!(ObjectManifest::plan_parts(0, 4).is_empty());
    }

    #[test]
    fn range_mapping_spans_parts() {
        let m = ObjectManifest { size: 10, encrypted: false, enc_header: None, parts: vec![part(0, 0, 4), part(1, 4, 4), part(2, 8, 2)] };
        let r = m.parts_for_range(3, 6);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].1, r[0].2), (3, 1));
        assert_eq!((r[1].1, r[1].2), (0, 4));
        assert_eq!((r[2].1, r[2].2), (0, 1));
    }

    #[test]
    fn validation_detects_gaps() {
        let mut m = ObjectManifest { size: 10, encrypted: false, enc_header: None, parts: vec![part(0, 0, 4), part(1, 5, 5)] };
        assert!(m.validate().is_err());
        m.parts[1].offset = 4;
        assert!(m.validate().is_err(), "size must equal the sum of part lengths");
        m.size = 9;
        assert!(m.validate().is_ok());
        m.size = 11;
        assert!(m.validate().is_err());
    }
}

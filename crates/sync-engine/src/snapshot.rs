//! Serializable index snapshots exchanged between devices. Paths are the identity because
//! numeric node ids are local to each database.

use rustidrive_metadata_store::Device;
use rustidrive_storage_engine::ObjectManifest;
use serde::{Deserialize, Serialize};

/// Tag used for index blobs on the storage provider.
pub const INDEX_TAG: &str = "rustidrive-index";

/// Tombstones older than this are dropped from snapshots.
pub const TOMBSTONE_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub mtime: i64,
    pub version: u64,
    pub modified_by: String,
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ObjectManifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enc_name: Option<String>,
}

impl IndexEntry {
    /// Content signature used by the merge to detect changes.
    pub fn signature(&self) -> String {
        let parts: Vec<String> = self.manifest.as_ref().map(|m| m.parts.iter().map(|p| p.stored.id.clone()).collect()).unwrap_or_default();
        format!("{}|{}|{}|{}|{}|{}|{}", self.kind, self.size, self.deleted, self.mtime, parts.join(","), self.checksum.as_deref().unwrap_or(""), self.enc_name.as_deref().unwrap_or(""))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSnapshot {
    pub format: u8,
    pub revision: u64,
    pub generated_by: String,
    pub generated_at: i64,
    pub entries: Vec<IndexEntry>,
    #[serde(default)]
    pub devices: Vec<Device>,
}

impl IndexSnapshot {
    pub fn new(revision: u64, generated_by: &str, entries: Vec<IndexEntry>, devices: Vec<Device>) -> Self {
        Self { format: 1, revision, generated_by: generated_by.to_string(), generated_at: chrono::Utc::now().timestamp_millis(), entries, devices }
    }

    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }

    pub fn from_json(bytes: &[u8]) -> rustidrive_app_core::Result<Self> {
        let s: IndexSnapshot = serde_json::from_slice(bytes).map_err(|e| rustidrive_app_core::RustDriveError::Other(format!("index snapshot is not valid: {e}")))?;
        if s.format != 1 {
            return Err(rustidrive_app_core::RustDriveError::Unsupported(format!("index snapshot format {}", s.format)));
        }
        Ok(s)
    }

    /// Drops expired tombstones.
    pub fn prune(&mut self, now: i64) {
        self.entries.retain(|e| !e.deleted || e.deleted_at.map(|t| now - t < TOMBSTONE_TTL_MS).unwrap_or(true));
    }

    pub fn get(&self, path: &str) -> Option<&IndexEntry> {
        self.entries.iter().find(|e| e.path == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_covers_content_and_mtime_but_not_favorites() {
        let a = IndexEntry { path: "/a".into(), kind: "file".into(), size: 1, mtime: 1, version: 1, modified_by: "d".into(), deleted: false, deleted_at: None, manifest: None, checksum: None, favorite: false, enc_name: None };
        let mut b = a.clone();
        b.mtime = 2;
        assert_ne!(a.signature(), b.signature());
        b.mtime = 1;
        b.favorite = true;
        assert_eq!(a.signature(), b.signature());
    }

    #[test]
    fn snapshot_roundtrip_and_prune() {
        let e = IndexEntry { path: "/a".into(), kind: "file".into(), size: 1, mtime: 1, version: 1, modified_by: "d".into(), deleted: true, deleted_at: Some(0), manifest: None, checksum: None, favorite: false, enc_name: None };
        let mut s = IndexSnapshot::new(3, "dev", vec![e], vec![]);
        let bytes = s.to_json().unwrap();
        let back = IndexSnapshot::from_json(&bytes).unwrap();
        assert_eq!(back, s);
        s.prune(TOMBSTONE_TTL_MS + 1);
        assert!(s.entries.is_empty());
    }

    #[test]
    fn rejects_unknown_format() {
        assert!(IndexSnapshot::from_json(br#"{"format":2,"revision":1,"generatedBy":"x","generatedAt":0,"entries":[]}"#).is_err());
    }
}

//! The `StorageProvider` abstraction every backend implements.

use async_trait::async_trait;
use rustidrive_app_core::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::AsyncRead;

/// Provider-specific locator for one stored part. The engine treats it as opaque; the
/// provider that created it understands the fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StoredPart {
    /// Provider identifier, e.g. `telegram`, `local`, `memory`.
    pub provider: String,
    /// Opaque id (message id, file path, key).
    pub id: String,
    /// Extra fields the provider needs (document id, access hash, file reference, dc).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub access: HashMap<String, String>,
    /// Bytes stored.
    pub size: u64,
    /// BLAKE3 (hex) of the stored bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
}

/// Verified limits of a backend for the *current account*.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Maximum size of a single part that can be stored.
    pub max_part_bytes: u64,
    /// True when the account allows larger parts (e.g. Telegram Premium 4 GiB).
    pub premium: bool,
    /// Human readable note shown in the UI; never claims "unlimited".
    pub note: String,
    /// Preferred size for streaming sub-chunks (Telegram: 512 KiB).
    pub stream_chunk_bytes: u32,
    /// Whether range reads are supported natively.
    pub range_reads: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub detail: String,
}

/// Progress of a streamed part upload: `(bytes_done, bytes_total)`.
pub type PartProgress = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// A storage backend. Implementations must be `Send + Sync` and cancellation safe: dropping the
/// future returned by any method must leave the backend in a consistent state.
#[async_trait]
pub trait StorageProvider: Send + Sync {
    fn name(&self) -> &'static str;

    async fn capabilities(&self) -> Result<Capabilities>;

    /// Stores a small blob fully in memory (index documents, thumbnails).
    async fn put_blob(&self, data: &[u8], name: &str, tag: &str) -> Result<StoredPart>;

    /// Reads a small blob previously stored with `put_blob`.
    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>>;

    /// Streams a part of known size from `data`. `resume_state` is an opaque provider state
    /// (e.g. Telegram `file_id` + completed 512 KiB parts) that lets an interrupted upload continue.
    /// Returns the stored part and an optional new resume state.
    async fn put_part_stream(
        &self,
        data: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        name: &str,
        resume_state: Option<serde_json::Value>,
        progress: Option<PartProgress>,
    ) -> Result<(StoredPart, Option<serde_json::Value>)>;

    /// Reads `[offset, offset+len)` of a stored part.
    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>>;

    /// Deletes parts. Missing parts are not an error.
    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()>;

    /// Finds the newest blob carrying `tag` (used to locate the remote index snapshot).
    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>>;

    /// Cheap connectivity probe.
    async fn health(&self) -> Result<HealthStatus>;
}

/// Computes the BLAKE3 hex digest of `data`.
pub fn checksum(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// Verifies a stored part's checksum when one is recorded.
pub fn verify(part: &StoredPart, data: &[u8]) -> Result<()> {
    if data.len() as u64 != part.size {
        return Err(rustidrive_app_core::RustDriveError::Integrity(format!(
            "part {} has {} bytes, expected {}",
            part.id,
            data.len(),
            part.size
        )));
    }
    if let Some(expected) = &part.checksum {
        let actual = checksum(data);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(rustidrive_app_core::RustDriveError::Integrity(format!("part {} failed BLAKE3 verification", part.id)));
        }
    }
    Ok(())
}

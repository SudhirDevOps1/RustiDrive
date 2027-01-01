//! Repository contract. The sync, transfer, cache and filesystem engines depend on this
//! trait (and the tests use the same SQLite implementation against a temp file).

use async_trait::async_trait;
use rustidrive_app_core::Result;
use rustidrive_storage_engine::ObjectManifest;

use crate::model::*;

/// Snapshot of the index the last time this device agreed with the remote index. Used as
/// the common ancestor for three-way merges.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBase {
    /// Revision of the remote snapshot this device last agreed with.
    pub remote_revision: u64,
    /// Raw snapshot JSON (format owned by the sync engine).
    pub json: String,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStats {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub pending: u64,
    pub conflicts: u64,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchFilters {
    pub kind: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub modified_after: Option<i64>,
    pub modified_before: Option<i64>,
    pub extension: Option<String>,
    pub favorites_only: bool,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyticsRow {
    pub day: String,
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub files: u64,
}

#[async_trait]
pub trait MetadataRepository: Send + Sync {
    // Nodes
    async fn node_by_id(&self, id: i64) -> Result<Option<Node>>;
    async fn resolve(&self, path: &str) -> Result<Option<Node>>;
    async fn children(&self, parent_id: i64) -> Result<Vec<Node>>;
    async fn insert_node(&self, node: &Node) -> Result<Node>;
    async fn update_node(&self, node: &Node) -> Result<()>;
    async fn set_deleted(&self, id: i64, at: i64, device: &str) -> Result<()>;
    async fn subtree(&self, id: i64) -> Result<Vec<Node>>;
    async fn node_path(&self, id: i64) -> Result<String>;
    async fn move_node(&self, id: i64, new_parent: i64, new_name: &str, device: &str) -> Result<()>;
    async fn stats(&self) -> Result<DriveStats>;
    async fn recent(&self, limit: u32) -> Result<Vec<Node>>;
    async fn favorites(&self) -> Result<Vec<Node>>;
    async fn offline(&self) -> Result<Vec<Node>>;
    async fn search(&self, query: &str, filters: &SearchFilters, limit: u32) -> Result<Vec<Node>>;
    async fn duplicates(&self) -> Result<Vec<Vec<Node>>>;
    async fn conflicts(&self) -> Result<Vec<Node>>;
    async fn live_nodes(&self) -> Result<Vec<Node>>;
    async fn tombstones(&self) -> Result<Vec<Node>>;
    async fn purge_tombstones(&self, older_than_ms: i64) -> Result<u64>;
    async fn replace_index(&self, nodes: &[Node]) -> Result<()>;

    // Versions
    async fn add_version(&self, v: &VersionRecord) -> Result<()>;
    async fn versions(&self, node_id: i64) -> Result<Vec<VersionRecord>>;

    // Devices / kv / sync base
    async fn upsert_device(&self, d: &Device) -> Result<()>;
    async fn devices(&self) -> Result<Vec<Device>>;
    async fn remove_device(&self, id: &str) -> Result<()>;
    async fn kv_get(&self, key: &str) -> Result<Option<String>>;
    async fn kv_set(&self, key: &str, value: &str) -> Result<()>;
    async fn kv_delete(&self, key: &str) -> Result<()>;
    async fn sync_base(&self) -> Result<Option<SyncBase>>;
    async fn set_sync_base(&self, base: &SyncBase) -> Result<()>;

    // Transfers
    async fn insert_transfer(&self, t: &TransferRecord) -> Result<()>;
    async fn update_transfer(&self, t: &TransferRecord) -> Result<()>;
    async fn transfers(&self) -> Result<Vec<TransferRecord>>;
    async fn transfer(&self, id: &str) -> Result<Option<TransferRecord>>;
    async fn delete_transfer(&self, id: &str) -> Result<()>;
    async fn clear_finished_transfers(&self) -> Result<u64>;
    async fn active_transfers_for(&self, path: &str, kind: TransferKind) -> Result<Vec<TransferRecord>>;

    // Cache
    async fn cache_upsert(&self, e: &CacheEntry) -> Result<()>;
    async fn cache_list(&self) -> Result<Vec<CacheEntry>>;
    async fn cache_get(&self, node_id: i64) -> Result<Option<CacheEntry>>;
    async fn cache_remove(&self, node_id: i64) -> Result<()>;

    // Change queue
    async fn record_change(&self, node_id: i64, op: &str) -> Result<()>;
    async fn unsynced_changes(&self) -> Result<Vec<ChangeRecord>>;
    async fn mark_changes_synced(&self, up_to_seq: i64) -> Result<u64>;

    // Analytics
    async fn record_transfer_bytes(&self, kind: TransferKind, bytes: u64, files: u64) -> Result<()>;
    async fn analytics(&self, days: u32) -> Result<Vec<AnalyticsRow>>;

    // Maintenance
    async fn integrity_check(&self) -> Result<Vec<String>>;
    async fn backup_to(&self, path: &str) -> Result<()>;
    async fn vacuum(&self) -> Result<()>;

    // Helpers for manifests
    async fn set_manifest(&self, id: i64, manifest: &ObjectManifest, checksum: Option<String>, size: u64, device: &str) -> Result<()>;
}

//! Platform-agnostic drive operations. Every method is async and touches only local
//! state except ranged reads, which go through the cache (small files are cached whole;
//! large files are fetched as ranged reads from the provider).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rustidrive_app_core::{RustDriveError, Result};
use rustidrive_cache_engine::CacheEngine;
use rustidrive_encryption::MasterKey;
use rustidrive_metadata_store::{LocalState, MetadataRepository, Node, NodeKind};
use rustidrive_storage_engine::ObjectStore;
use rustidrive_transfer_engine::TransferEngine;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tracing::debug;

use crate::{EntryInfo, VirtualFilesystem};

/// Open handles that have received writes: path -> staging file (plaintext, owner-only).
struct DirtyHandle {
    staging: PathBuf,
    written: bool,
}

pub struct DriveBackend {
    pub repo: Arc<dyn MetadataRepository>,
    pub store: Arc<ObjectStore>,
    pub transfers: Arc<TransferEngine>,
    pub cache: Arc<CacheEngine>,
    pub key: rustidrive_transfer_engine::engine::KeySource,
    pub device_id: String,
    dirty: Mutex<HashMap<String, DirtyHandle>>,
}

fn ms_to_system(ms: i64) -> std::time::SystemTime {
    let base = std::time::UNIX_EPOCH;
    if ms >= 0 {
        base + std::time::Duration::from_millis(ms as u64)
    } else {
        base - std::time::Duration::from_millis(ms.unsigned_abs())
    }
}

impl DriveBackend {
    pub fn new(
        repo: Arc<dyn MetadataRepository>,
        store: Arc<ObjectStore>,
        transfers: Arc<TransferEngine>,
        cache: Arc<CacheEngine>,
        key: rustidrive_transfer_engine::engine::KeySource,
        device_id: String,
    ) -> Self {
        Self { repo, store, transfers, cache, key, device_id, dirty: Mutex::new(HashMap::new()) }
    }

    pub fn mtime_of(node: &Node) -> std::time::SystemTime {
        ms_to_system(node.mtime)
    }

    async fn node(&self, path: &str) -> Result<Node> {
        self.repo.resolve(path).await?.ok_or_else(|| RustDriveError::NotFound(path.to_string()))
    }

    fn key_now(&self) -> Option<MasterKey> {
        (self.key)()
    }

    async fn ensure_parents(&self, path: &str) -> Result<i64> {
        let parent = rustidrive_metadata_store::parent_path(path);
        if parent == "/" {
            return Ok(1);
        }
        if let Some(n) = self.repo.resolve(&parent).await? {
            return if n.is_dir() { Ok(n.id) } else { Err(RustDriveError::InvalidArgument("parent is a file".into())) };
        }
        self.mkdir(&parent).await?;
        self.node(&parent).await.map(|n| n.id)
    }

    /// Prepares an existing file for writing: fetches the current content into a plaintext
    /// staging copy (owner-only permissions) that later replaces the remote object.
    pub async fn open_for_write(&self, path: &str) -> Result<()> {
        if self.dirty.lock().expect("dirty").contains_key(path) {
            return Ok(());
        }
        let n = self.node(path).await?;
        if n.is_dir() {
            return Err(RustDriveError::InvalidArgument("is a directory".into()));
        }
        let staging = self.staging_path(n.id);
        if let Some(p) = staging.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let mut f = tokio::fs::File::create(&staging).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600)).await;
        }
        if let Some(m) = &n.manifest {
            self.store.download(m, self.key_now().as_ref(), &mut f).await?;
        }
        f.sync_all().await?;
        self.dirty.lock().expect("dirty").insert(path.to_string(), DirtyHandle { staging, written: false });
        Ok(())
    }

    fn staging_path(&self, node_id: i64) -> PathBuf {
        self.cache.dir().join("staging").join(format!("{node_id}.tmp"))
    }
}

#[async_trait]
impl VirtualFilesystem for DriveBackend {
    async fn entry(&self, path: &str) -> Result<EntryInfo> {
        let n = self.node(path).await?;
        Ok(EntryInfo { name: n.name.clone(), is_dir: n.is_dir(), size: n.size, mtime_ms: n.mtime })
    }

    async fn list_dir(&self, path: &str) -> Result<Vec<EntryInfo>> {
        let dir = self.node(path).await?;
        if !dir.is_dir() {
            return Err(RustDriveError::InvalidArgument("not a directory".into()));
        }
        Ok(self.repo.children(dir.id).await?.into_iter().map(|n| { let is_dir = n.is_dir(); let size = n.size; let mtime_ms = n.mtime; EntryInfo { name: n.name, is_dir, size, mtime_ms } }).collect())
    }

    async fn read_at(&self, path: &str, offset: u64, len: u64) -> Result<Vec<u8>> {
        let staging = self.dirty.lock().expect("dirty").get(path).map(|h| h.staging.clone());
        if let Some(staging) = staging {
            let mut f = tokio::fs::File::open(&staging).await?;
            f.seek(std::io::SeekFrom::Start(offset)).await?;
            let mut buf = vec![0u8; len.min(16 * 1024 * 1024) as usize];
            let n = f.read(&mut buf).await?;
            buf.truncate(n);
            return Ok(buf);
        }
        let n = self.node(path).await?;
        if n.is_dir() {
            return Err(RustDriveError::InvalidArgument("is a directory".into()));
        }
        if n.manifest.is_none() {
            return Err(RustDriveError::Other("file is not uploaded yet".into()));
        }
        self.cache.read_range(&n, &self.store, self.key_now().as_ref(), offset, len).await
    }

    async fn mkdir(&self, path: &str) -> Result<()> {
        if self.repo.resolve(path).await?.is_some() {
            return Err(RustDriveError::AlreadyExists(path.into()));
        }
        let parent = self.ensure_parents(path).await?;
        let name = rustidrive_metadata_store::base_name(path);
        if !rustidrive_metadata_store::is_valid_name(&name) {
            return Err(RustDriveError::InvalidArgument(format!("invalid name {name:?}")));
        }
        let n = self.repo.insert_node(&Node::new_folder(Some(parent), &name, &self.device_id)).await?;
        self.repo.record_change(n.id, "mkdir").await?;
        Ok(())
    }

    async fn create_file(&self, path: &str) -> Result<()> {
        if self.repo.resolve(path).await?.is_some() {
            return Err(RustDriveError::AlreadyExists(path.into()));
        }
        let parent = self.ensure_parents(path).await?;
        let name = rustidrive_metadata_store::base_name(path);
        if !rustidrive_metadata_store::is_valid_name(&name) {
            return Err(RustDriveError::InvalidArgument(format!("invalid name {name:?}")));
        }
        let mut n = Node::new_folder(Some(parent), &name, &self.device_id);
        n.kind = NodeKind::File;
        n.local_state = LocalState::Pending;
        let n = self.repo.insert_node(&n).await?;
        self.repo.record_change(n.id, "create").await?;
        let staging = self.staging_path(n.id);
        if let Some(p) = staging.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let f = tokio::fs::File::create(&staging).await?;
        drop(f);
        self.dirty.lock().expect("dirty").insert(path.to_string(), DirtyHandle { staging, written: false });
        Ok(())
    }

    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<u32> {
        let staging = {
            let mut dirty = self.dirty.lock().expect("dirty");
            let h = dirty.get_mut(path).ok_or_else(|| RustDriveError::NotFound("file is not open for writing".into()))?;
            h.written = true;
            h.staging.clone()
        };
        let mut f = tokio::fs::OpenOptions::new().write(true).open(&staging).await?;
        f.seek(std::io::SeekFrom::Start(offset)).await?;
        f.write_all(data).await?;
        Ok(data.len() as u32)
    }

    async fn release(&self, path: &str, written: bool) -> Result<()> {
        let (staging, had_writes) = {
            let mut dirty = self.dirty.lock().expect("dirty");
            match dirty.remove(path) {
                Some(h) => (h.staging, h.written || written),
                None => return Ok(()),
            }
        };
        if !had_writes {
            // Created but never written: a zero-byte file still becomes a real (empty) object.
        }
        let n = self.node(path).await?;
        let size = tokio::fs::metadata(&staging).await.map(|m| m.len()).unwrap_or(0);
        debug!(path, size, "drive: releasing edited file; queuing upload");
        // Replace content: upload the staging file to the node's path.
        let mut n = n;
        n.size = size;
        n.local_state = LocalState::Uploading;
        self.repo.update_node(&n).await?;
        let rec = rustidrive_metadata_store::TransferRecord {
            id: uuid::Uuid::new_v4().to_string(),
            kind: rustidrive_metadata_store::TransferKind::Upload,
            path: path.to_string(),
            local: staging.to_string_lossy().into_owned(),
            state: rustidrive_metadata_store::TransferState::Queued,
            bytes_done: 0,
            total: size,
            error: None,
            created_at: chrono::Utc::now().timestamp_millis(),
            finished_at: None,
            priority: 5,
            manifest: None,
            attempts: 0,
        };
        self.transfers.insert_external(rec).await?;
        Ok(())
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let n = self.node(from).await?;
        let parent = rustidrive_metadata_store::parent_path(to);
        let parent_node = self.node(&parent).await?;
        if !parent_node.is_dir() {
            return Err(RustDriveError::InvalidArgument("destination parent is not a folder".into()));
        }
        self.repo.move_node(n.id, parent_node.id, &rustidrive_metadata_store::base_name(to), &self.device_id).await?;
        self.repo.record_change(n.id, "rename").await?;
        if let Some(h) = self.dirty.lock().expect("dirty").remove(from) {
            self.dirty.lock().expect("dirty").insert(to.to_string(), h);
        }
        Ok(())
    }

    async fn remove(&self, path: &str) -> Result<()> {
        let n = self.node(path).await?;
        let removed = self.repo.subtree(n.id).await?;
        self.repo.set_deleted(n.id, chrono::Utc::now().timestamp_millis(), &self.device_id).await?;
        self.repo.record_change(n.id, "delete").await?;
        self.dirty.lock().expect("dirty").remove(path);
        // Remote parts are deleted after the index is updated so a crash leaves orphans
        // (harmless, cleaned by the next sync) rather than dangling references.
        for r in removed {
            if let Some(m) = r.manifest {
                let store = Arc::clone(&self.store);
                tokio::spawn(async move {
                    if let Err(e) = store.delete(&m).await {
                        debug!(error = %e, "drive: could not delete remote parts (orphan left behind)");
                    }
                });
            }
        }
        Ok(())
    }

    async fn set_mtime(&self, path: &str, mtime_ms: i64) -> Result<()> {
        let mut n = self.node(path).await?;
        n.mtime = mtime_ms;
        self.repo.update_node(&n).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_metadata_store::SqliteRepository;
    use rustidrive_storage_engine::memory::MemoryProvider;

    async fn backend() -> (DriveBackend, Arc<SqliteRepository>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Arc::new(SqliteRepository::open(&dir.path().join("m.db")).unwrap());
        let repo_dyn: Arc<dyn MetadataRepository> = repo.clone();
        let store = Arc::new(ObjectStore::new(Arc::new(MemoryProvider::new())));
        let key: rustidrive_transfer_engine::engine::KeySource = Arc::new(|| None);
        let transfers = TransferEngine::new(repo_dyn.clone(), store.clone(), key.clone(), "dev".into());
        transfers.start().await;
        let cache = Arc::new(CacheEngine::new(dir.path().join("cache"), repo_dyn.clone(), 64 * 1024 * 1024, None).unwrap());
        (DriveBackend::new(repo_dyn, store, transfers, cache, key, "dev".into()), repo, dir)
    }

    #[tokio::test]
    async fn mkdir_list_create_write_release_read() {
        let (b, _repo, _d) = backend().await;
        b.mkdir("/Projects").await.unwrap();
        b.create_file("/Projects/notes.txt").await.unwrap();
        b.write_at("/Projects/notes.txt", 0, b"hello ").await.unwrap();
        b.write_at("/Projects/notes.txt", 6, b"drive").await.unwrap();
        b.release("/Projects/notes.txt", true).await.unwrap();
        // Wait for the upload.
        for _ in 0..200 {
            let n = b.repo.resolve("/Projects/notes.txt").await.unwrap().unwrap();
            if n.manifest.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let n = b.repo.resolve("/Projects/notes.txt").await.unwrap().unwrap();
        assert_eq!(n.size, 11);
        assert_eq!(b.read_at("/Projects/notes.txt", 0, 100).await.unwrap(), b"hello drive");
        let list = b.list_dir("/Projects").await.unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].name == "notes.txt");
    }

    #[tokio::test]
    async fn rename_and_remove_with_tombstone() {
        let (b, _repo, _d) = backend().await;
        b.mkdir("/A").await.unwrap();
        b.rename("/A", "/B").await.unwrap();
        assert!(b.repo.resolve("/A").await.unwrap().is_none());
        assert!(b.repo.resolve("/B").await.unwrap().is_some());
        b.remove("/B").await.unwrap();
        assert!(b.repo.resolve("/B").await.unwrap().is_none());
        assert_eq!(b.repo.tombstones().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn duplicate_create_is_rejected() {
        let (b, _repo, _d) = backend().await;
        b.mkdir("/X").await.unwrap();
        assert!(matches!(b.mkdir("/X").await, Err(RustDriveError::AlreadyExists(_))));
        assert!(matches!(b.entry("/nope").await, Err(RustDriveError::NotFound(_))));
    }
}

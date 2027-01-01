//! Cache operations over the local filesystem and the metadata repository.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rustidrive_app_core::{Result, RustDriveError};
use rustidrive_encryption::{DecryptingReader, EncryptingWriter, MasterKey};
use rustidrive_metadata_store::{CacheEntry, MetadataRepository, Node};
use rustidrive_storage_engine::ObjectStore;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tracing::{debug, info, warn};

use crate::lru::{select_evictions, LruEntry};

/// Files up to this size are cached on first ranged read.
pub const SMALL_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub used_bytes: u64,
    pub max_bytes: u64,
    pub entries: u64,
    pub pinned_bytes: u64,
    pub dirty_bytes: u64,
    pub encrypted: bool,
}

pub struct CacheEngine {
    dir: PathBuf,
    repo: Arc<dyn MetadataRepository>,
    limit: AtomicU64,
    cache_key: Option<MasterKey>,
}

impl CacheEngine {
    pub fn new(dir: impl AsRef<Path>, repo: Arc<dyn MetadataRepository>, limit_bytes: u64, cache_key: Option<MasterKey>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(dir.join("blobs"))?;
        Ok(Self { dir, repo, limit: AtomicU64::new(limit_bytes), cache_key })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::SeqCst);
    }

    pub fn limit(&self) -> u64 {
        self.limit.load(Ordering::SeqCst)
    }

    pub fn is_encrypted(&self) -> bool {
        self.cache_key.is_some()
    }

    fn blob_path(&self, node_id: i64) -> PathBuf {
        self.dir.join("blobs").join(format!("{node_id:016x}.bin"))
    }

    pub async fn stats(&self) -> Result<CacheStats> {
        let entries = self.repo.cache_list().await?;
        let mut s = CacheStats { max_bytes: self.limit(), encrypted: self.is_encrypted(), entries: entries.len() as u64, ..Default::default() };
        for e in &entries {
            s.used_bytes += e.size;
            if e.pinned {
                s.pinned_bytes += e.size;
            }
            if e.dirty {
                s.dirty_bytes += e.size;
            }
        }
        Ok(s)
    }

    /// Returns the local plaintext path if cached, otherwise fetches the whole file.
    pub async fn fetch(&self, node: &Node, store: &ObjectStore, vault_key: Option<&MasterKey>) -> Result<PathBuf> {
        if let Some(e) = self.repo.cache_get(node.id).await? {
            let p = self.blob_path(node.id);
            if p.exists() && tokio::fs::metadata(&p).await.map(|m| m.len() == e.size).unwrap_or(false) && !e.dirty {
                let mut e2 = e;
                e2.atime = chrono::Utc::now().timestamp_millis();
                self.repo.cache_upsert(&e2).await?;
                return Ok(p);
            }
        }
        let manifest = node.manifest.clone().ok_or_else(|| RustDriveError::NotFound("file has no stored content".into()))?;
        let tmp = self.blob_path(node.id).with_extension("tmp");
        let file = tokio::fs::File::create(&tmp).await?;
        match &self.cache_key {
            Some(k) => {
                let mut w = EncryptingWriter::new(file, k, rustidrive_encryption::format::DEFAULT_CHUNK, node.size);
                store.download(&manifest, vault_key, &mut w).await?;
                w.shutdown().await?;
            }
            None => {
                let mut f = file;
                store.download(&manifest, vault_key, &mut f).await?;
                f.sync_all().await?;
            }
        }
        tokio::fs::rename(&tmp, self.blob_path(node.id)).await?;
        let stored_len = tokio::fs::metadata(self.blob_path(node.id)).await?.len();
        self.repo.cache_upsert(&CacheEntry { node_id: node.id, path: self.repo.node_path(node.id).await?, size: stored_len, atime: chrono::Utc::now().timestamp_millis(), pinned: node.pinned, checksum: node.checksum.clone(), dirty: false }).await?;
        self.enforce_limit().await?;
        Ok(self.blob_path(node.id))
    }

    /// Reads a plaintext range. Whole small files are cached; large files are fetched as
    /// a ranged read from the provider without caching.
    pub async fn read_range(&self, node: &Node, store: &ObjectStore, vault_key: Option<&MasterKey>, offset: u64, len: u64) -> Result<Vec<u8>> {
        let cached = self.repo.cache_get(node.id).await?;
        let path = self.blob_path(node.id);
        if let Some(e) = cached.filter(|e| !e.dirty) {
            if path.exists() {
                let mut e2 = e.clone();
                e2.atime = chrono::Utc::now().timestamp_millis();
                self.repo.cache_upsert(&e2).await?;
                return self.read_local(&path, offset, len).await;
            }
        }
        if node.size <= SMALL_FILE_BYTES {
            let p = self.fetch(node, store, vault_key).await?;
            return self.read_local(&p, offset, len).await;
        }
        store.read_range(node.manifest.as_ref().ok_or_else(|| RustDriveError::NotFound("file has no stored content".into()))?, vault_key, offset, len).await
    }

    async fn read_local(&self, path: &Path, offset: u64, len: u64) -> Result<Vec<u8>> {
        match &self.cache_key {
            Some(k) => {
                let mut f = tokio::fs::File::open(path).await?;
                rustidrive_encryption::stream::decrypt_range(&mut f, k, offset, len).await.map_err(|e| RustDriveError::Crypto(e.to_string()))
            }
            None => {
                let mut f = tokio::fs::File::open(path).await?;
                f.seek(std::io::SeekFrom::Start(offset)).await?;
                let mut buf = vec![0u8; len.min(64 * 1024 * 1024) as usize];
                let n = f.read(&mut buf).await?;
                buf.truncate(n);
                Ok(buf)
            }
        }
    }

    /// Creates a writable staging copy of `node` (fetching the current content first for
    /// existing files). The entry is marked dirty until `mark_clean` is called.
    pub async fn open_dirty(&self, node: &Node, store: &ObjectStore, vault_key: Option<&MasterKey>) -> Result<PathBuf> {
        let path = self.fetch(node, store, vault_key).await?;
        let mut e = self.repo.cache_get(node.id).await?.unwrap_or(CacheEntry { node_id: node.id, path: String::new(), size: 0, atime: 0, pinned: node.pinned, checksum: None, dirty: true });
        e.dirty = true;
        self.repo.cache_upsert(&e).await?;
        Ok(path)
    }

    pub async fn mark_clean(&self, node_id: i64) -> Result<()> {
        if let Some(mut e) = self.repo.cache_get(node_id).await? {
            e.dirty = false;
            self.repo.cache_upsert(&e).await?;
        }
        Ok(())
    }

    pub async fn set_pinned(&self, node_id: i64, pinned: bool) -> Result<()> {
        if let Some(mut e) = self.repo.cache_get(node_id).await? {
            e.pinned = pinned;
            self.repo.cache_upsert(&e).await?;
        }
        Ok(())
    }

    /// Evicts least-recently-used entries until the cache fits its limit.
    pub async fn enforce_limit(&self) -> Result<u64> {
        let entries = self.repo.cache_list().await?;
        let lru: Vec<LruEntry> = entries.iter().map(|e| LruEntry { id: e.node_id, size: e.size, atime: e.atime, pinned: e.pinned, dirty: e.dirty }).collect();
        let victims = select_evictions(&lru, self.limit());
        let mut freed = 0;
        for id in &victims {
            if let Some(e) = entries.iter().find(|e| e.node_id == *id) {
                freed += e.size;
            }
            let _ = tokio::fs::remove_file(self.blob_path(*id)).await;
            self.repo.cache_remove(*id).await?;
        }
        if !victims.is_empty() {
            debug!(count = victims.len(), freed, "cache evicted entries");
        }
        Ok(freed)
    }

    pub async fn clear(&self) -> Result<u64> {
        let entries = self.repo.cache_list().await?;
        let mut removed = 0;
        for e in &entries {
            if e.dirty {
                warn!(node = e.node_id, "cache: refusing to delete a locally modified file that was not uploaded");
                continue;
            }
            let _ = tokio::fs::remove_file(self.blob_path(e.node_id)).await;
            self.repo.cache_remove(e.node_id).await?;
            removed += e.size;
        }
        Ok(removed)
    }

    /// Re-checks sizes and digests of cached files. Returns the ids of corrupt entries (also removed).
    pub async fn verify(&self) -> Result<Vec<i64>> {
        let entries = self.repo.cache_list().await?;
        let mut corrupt = Vec::new();
        for e in &entries {
            let p = self.blob_path(e.node_id);
            let Ok(meta) = tokio::fs::metadata(&p).await else {
                corrupt.push(e.node_id);
                continue;
            };
            if meta.len() != e.size {
                corrupt.push(e.node_id);
                continue;
            }
            if let Some(expected) = &e.checksum {
                if let Some(k) = &self.cache_key {
                    let Ok(f) = tokio::fs::File::open(&p).await else { corrupt.push(e.node_id); continue };
                    let mut r = DecryptingReader::new(f, k);
                    let mut h = HashWriter(blake3::Hasher::new());
                    if tokio::io::copy(&mut r, &mut h).await.is_err() || h.0.finalize().to_hex().to_string() != *expected {
                        corrupt.push(e.node_id);
                    }
                } else {
                    let Ok(data) = tokio::fs::read(&p).await else { corrupt.push(e.node_id); continue };
                    if blake3::hash(&data).to_hex().to_string() != *expected {
                        corrupt.push(e.node_id);
                    }
                }
            }
        }
        for id in &corrupt {
            info!(node = id, "cache: removing corrupt entry");
            let _ = tokio::fs::remove_file(self.blob_path(*id)).await;
            self.repo.cache_remove(*id).await?;
        }
        Ok(corrupt)
    }
}

/// AsyncWrite adapter that feeds everything into a BLAKE3 hasher.
struct HashWriter(blake3::Hasher);

impl tokio::io::AsyncWrite for HashWriter {
    fn poll_write(mut self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
        self.0.update(buf);
        std::task::Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_metadata_store::{NodeKind, SqliteRepository};
    use rustidrive_storage_engine::{memory::MemoryProvider, object::{ObjectStore, MIN_PART_BYTES}};

    async fn setup(cache_key: Option<MasterKey>, limit: u64) -> (CacheEngine, Arc<ObjectStore>, Arc<SqliteRepository>, tempfile::TempDir, Node) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Arc::new(SqliteRepository::open(&dir.path().join("m.db")).unwrap());
        let store = Arc::new(ObjectStore::new(Arc::new(MemoryProvider::new())));
        let cache = CacheEngine::new(dir.path().join("cache"), repo.clone(), limit, cache_key).unwrap();
        let root = repo.resolve("/").await.unwrap().unwrap();
        let mut n = Node::new_folder(Some(root.id), "f.bin", "d");
        n.kind = NodeKind::File;
        n.size = 70_000;
        let n = repo.insert_node(&n).await.unwrap();
        let data: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
        let mut src = data.as_slice();
        let m = store.put_stream(&mut src, 70_000, "f", None, MIN_PART_BYTES, None, None, None).await.unwrap();
        repo.set_manifest(n.id, &m, Some(blake3::hash(&data).to_hex().to_string()), 70_000, "d").await.unwrap();
        let n = repo.node_by_id(n.id).await.unwrap().unwrap();
        (cache, store, repo, dir, n)
    }

    #[tokio::test]
    async fn fetch_caches_and_reads_ranges() {
        let (cache, store, _repo, _d, n) = setup(None, 10 * 1024 * 1024).await;
        let p = cache.fetch(&n, &store, None).await.unwrap();
        assert!(p.exists());
        assert_eq!(cache.stats().await.unwrap().entries, 1);
        let got = cache.read_range(&n, &store, None, 100, 50).await.unwrap();
        assert_eq!(&got[..], &(100..150u32).map(|i| (i % 251) as u8).collect::<Vec<_>>()[..]);
    }

    #[tokio::test]
    async fn encrypted_cache_roundtrips() {
        let key = MasterKey::generate();
        let (cache, store, _repo, _d, n) = setup(Some(key), 10 * 1024 * 1024).await;
        cache.fetch(&n, &store, None).await.unwrap();
        let blob = std::fs::read_dir(cache.dir().join("blobs")).unwrap().next().unwrap().unwrap().path();
        let raw = std::fs::read(&blob).unwrap();
        assert!(raw.starts_with(rustidrive_encryption::MAGIC));
        let plain: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
        assert!(!raw.windows(64).any(|w| w == &plain[..64]));
        let got = cache.read_range(&n, &store, None, 0, 70_000).await.unwrap();
        assert_eq!(got.len(), 70_000);
        assert!(cache.verify().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn limit_evicts_lru_but_not_pinned_or_dirty() {
        let (cache, store, repo, _d, n) = setup(None, 10 * 1024 * 1024).await;
        cache.fetch(&n, &store, None).await.unwrap();
        cache.set_limit(10);
        let freed = cache.enforce_limit().await.unwrap();
        assert!(freed >= 70_000);
        assert_eq!(cache.stats().await.unwrap().entries, 0);
        // dirty entries are never evicted
        cache.set_limit(1024 * 1024);
        cache.fetch(&n, &store, None).await.unwrap();
        cache.open_dirty(&n, &store, None).await.unwrap();
        cache.set_limit(0);
        cache.enforce_limit().await.unwrap();
        assert_eq!(cache.stats().await.unwrap().entries, 1);
        let cleared = cache.clear().await.unwrap();
        assert_eq!(cleared, 0);
        let _ = repo;
    }

    #[tokio::test]
    async fn verify_removes_corrupt_entries() {
        let (cache, store, _repo, _d, n) = setup(None, 10 * 1024 * 1024).await;
        let p = cache.fetch(&n, &store, None).await.unwrap();
        let mut data = std::fs::read(&p).unwrap();
        data[10] ^= 0xff;
        std::fs::write(&p, data).unwrap();
        let corrupt = cache.verify().await.unwrap();
        assert_eq!(corrupt, vec![n.id]);
        assert_eq!(cache.stats().await.unwrap().entries, 0);
    }
}

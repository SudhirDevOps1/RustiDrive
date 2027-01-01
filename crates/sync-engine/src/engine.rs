//! Drives a synchronisation round: load local + remote snapshots, merge, apply, publish.

use std::sync::Arc;

use rustidrive_app_core::{Result, RustDriveError};
use rustidrive_encryption::{format as enc, MasterKey, MAGIC};
use rustidrive_metadata_store::{Device, LocalState, MetadataRepository, Node, NodeKind, SyncBase};
use rustidrive_storage_engine::ObjectStore;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::merge::{merge, Action};
use crate::snapshot::{IndexEntry, IndexSnapshot, INDEX_TAG};

/// Supplies the unlocked master key, or `None` while the vault is locked.
pub type KeySource = Arc<dyn Fn() -> Option<MasterKey> + Send + Sync>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub revision: u64,
    pub applied: u32,
    pub published: bool,
    pub conflicts: u32,
    pub deleted: u32,
    pub published_devices: usize,
    pub remote_found: bool,
    pub started_at: i64,
    pub finished_at: i64,
}

pub struct SyncEngine {
    repo: Arc<dyn MetadataRepository>,
    store: Arc<ObjectStore>,
    key: KeySource,
    device: Device,
}

impl SyncEngine {
    pub fn new(repo: Arc<dyn MetadataRepository>, store: Arc<ObjectStore>, key: KeySource, device: Device) -> Self {
        Self { repo, store, key, device }
    }

    /// Builds the local snapshot (live nodes and tombstones, with paths).
    pub async fn local_snapshot(&self, revision: u64) -> Result<IndexSnapshot> {
        let mut entries = Vec::new();
        let live = self.repo.live_nodes().await?;
        let mut paths = std::collections::HashMap::new();
        for n in &live {
            paths.insert(n.id, self.repo.node_path(n.id).await?);
        }
        for n in live.iter().filter(|n| n.parent_id.is_some()) {
            entries.push(IndexEntry {
                path: paths.get(&n.id).cloned().unwrap_or_default(),
                kind: n.kind.as_str().to_string(),
                size: n.size,
                mtime: n.mtime,
                version: n.version,
                modified_by: n.modified_by.clone(),
                deleted: false,
                deleted_at: None,
                manifest: n.manifest.clone(),
                checksum: n.checksum.clone(),
                favorite: n.favorite,
                enc_name: n.enc_name.clone(),
            });
        }
        for t in self.repo.tombstones().await? {
            if t.parent_id.is_none() {
                continue;
            }
            entries.push(IndexEntry {
                path: self.repo.node_path(t.id).await?,
                kind: t.kind.as_str().to_string(),
                size: 0,
                mtime: t.mtime,
                version: t.version,
                modified_by: t.modified_by.clone(),
                deleted: true,
                deleted_at: t.deleted_at,
                manifest: None,
                checksum: None,
                favorite: false,
                enc_name: None,
            });
        }
        let devices = self.repo.devices().await?;
        let mut s = IndexSnapshot::new(revision, &self.device.id, entries, devices);
        s.prune(chrono::Utc::now().timestamp_millis());
        Ok(s)
    }

    /// Fetches and decrypts the latest remote snapshot.
    pub async fn fetch_remote(&self) -> Result<Option<IndexSnapshot>> {
        let Some(part) = self.store.provider().find_latest_tagged(INDEX_TAG).await? else {
            return Ok(None);
        };
        let data = self.store.provider().get_blob(&part).await?;
        let plain: Vec<u8> = if data.starts_with(MAGIC) {
            let key = (self.key)().ok_or(RustDriveError::VaultLocked)?;
            enc::decrypt_bytes(&key, &data).map_err(|e| RustDriveError::Crypto(format!("remote index: {e}")))?
        } else {
            data
        };
        Ok(Some(IndexSnapshot::from_json(&plain)?))
    }

    fn serialize(&self, snap: &IndexSnapshot) -> Result<Vec<u8>> {
        let json = snap.to_json()?;
        if let Some(key) = (self.key)() {
            let (_, ct) = enc::encrypt_bytes(&key, enc::DEFAULT_CHUNK, &json).map_err(|e| RustDriveError::Crypto(e.to_string()))?;
            return Ok(ct);
        }
        Ok(json)
    }

    /// Ensures every folder along `path` (excluding the final segment) exists.
    async fn ensure_parents(&self, path: &str) -> Result<i64> {
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() <= 1 {
            return Ok(1);
        }
        let mut parent: Option<i64> = None;
        let mut prefix = String::new();
        for seg in &segments[..segments.len() - 1] {
            prefix.push('/');
            prefix.push_str(seg);
            match self.repo.resolve(&prefix).await? {
                Some(e) if e.is_dir() => parent = Some(e.id),
                Some(_) => return Err(RustDriveError::Conflict(format!("{seg} exists as a file"))),
                None => parent = Some(self.repo.insert_node(&Node::new_folder(parent, seg, "remote")).await?.id),
            }
        }
        Ok(parent.unwrap_or(1))
    }

    /// Applies one merged action to the local database.
    pub async fn apply_action(&self, action: &Action) -> Result<()> {
        match action {
            Action::PublishLocal { .. } => Ok(()),
            Action::DeleteLocal { path, deleted_at } => {
                if let Some(n) = self.repo.resolve(path).await? {
                    self.repo.set_deleted(n.id, *deleted_at, "remote").await?;
                }
                Ok(())
            }
            Action::ApplyRemote(e) | Action::ConflictCopy { remote: e, .. } => self.upsert_from_entry(e).await.map(|_| ()),
        }
    }

    async fn upsert_from_entry(&self, e: &IndexEntry) -> Result<Node> {
        let parent_id = self.ensure_parents(&e.path).await?;
        let name = rustidrive_metadata_store::base_name(&e.path);
        let existing = self.repo.resolve(&e.path).await?;
        let now = chrono::Utc::now().timestamp_millis();
        match existing {
            Some(mut n) => {
                n.kind = NodeKind::parse(&e.kind);
                n.size = e.size;
                n.mtime = e.mtime;
                n.version = e.version;
                n.modified_by = e.modified_by.clone();
                n.deleted = false;
                n.deleted_at = None;
                n.manifest = e.manifest.clone();
                n.checksum = e.checksum.clone();
                n.favorite = e.favorite;
                n.enc_name = e.enc_name.clone();
                n.local_state = LocalState::Synced;
                n.ctime = now.min(n.ctime);
                self.repo.update_node(&n).await?;
                Ok(n)
            }
            None => {
                let mut n = Node::new_folder(Some(parent_id), &name, &e.modified_by);
                n.kind = NodeKind::parse(&e.kind);
                n.size = e.size;
                n.mtime = e.mtime;
                n.ctime = e.mtime.min(now);
                n.version = e.version;
                n.modified_by = e.modified_by.clone();
                n.manifest = e.manifest.clone();
                n.checksum = e.checksum.clone();
                n.favorite = e.favorite;
                n.enc_name = e.enc_name.clone();
                n.local_state = LocalState::Synced;
                self.repo.insert_node(&n).await
            }
        }
    }

    /// Runs a full sync round.
    pub async fn run(&self) -> Result<SyncReport> {
        let started = chrono::Utc::now().timestamp_millis();
        let remote = self.fetch_remote().await?;
        let remote = match remote {
            Some(r) => r,
            None => {
                // Nothing published yet: publish the local index.
                let mut snap = self.local_snapshot(0).await?;
                snap.revision = 1;
                self.register_device(&mut snap).await?;
                self.publish(&snap, None).await?;
                self.finish_round(&snap).await?;
                return Ok(SyncReport { revision: 1, published: true, remote_found: false, started_at: started, finished_at: chrono::Utc::now().timestamp_millis(), ..Default::default() });
            }
        };
        let base = self.repo.sync_base().await?;
        let base_snap: Option<IndexSnapshot> = match base {
            Some(b) => serde_json::from_str(&b.json).ok(),
            None => None,
        };
        self.ensure_device_registered().await?;
        let local = self.local_snapshot(remote.revision).await?;
        let merged = merge(base_snap.as_ref(), &local, &remote);
        let mut report = SyncReport { revision: remote.revision, remote_found: true, conflicts: merged.conflicts.len() as u32, started_at: started, ..Default::default() };
        for a in &merged.actions {
            match a {
                Action::DeleteLocal { .. } => report.deleted += 1,
                Action::ApplyRemote(_) | Action::ConflictCopy { .. } => report.applied += 1,
                Action::PublishLocal { .. } => {}
            }
            if let Err(e) = self.apply_action(a).await {
                warn!(error = %e, "sync: could not apply action");
            }
        }
        // Merge device registries from both sides.
        let mut devices: std::collections::BTreeMap<String, Device> = std::collections::BTreeMap::new();
        for d in local.devices.iter().chain(remote.devices.iter()) {
            match devices.get(&d.id) {
                Some(cur) if cur.last_seen >= d.last_seen => {}
                _ => {
                    devices.insert(d.id.clone(), d.clone());
                }
            }
        }
        // `self.device` is already part of `local.devices` (registered at the start of the round).
        let merged_devices: Vec<Device> = devices.into_values().collect();
        for d in &merged_devices {
            self.repo.upsert_device(d).await?;
        }
        report.published_devices = merged_devices.len();

        let mut merged_snap = IndexSnapshot::new(remote.revision, &self.device.id, merged.merged.clone(), merged_devices.clone());
        if merged.needs_publish {
            merged_snap.revision = remote.revision + 1;
            self.publish(&merged_snap, Some(&remote)).await?;
            report.published = true;
            report.revision = merged_snap.revision;
        } else {
            merged_snap.revision = remote.revision;
        }
        self.finish_round(&merged_snap).await?;
        report.finished_at = chrono::Utc::now().timestamp_millis();
        info!(applied = report.applied, published = report.published, conflicts = report.conflicts, revision = report.revision, "sync complete");
        Ok(report)
    }

    /// Adds this device (with a fresh `last_seen`) to a device list and persists the registry.
    async fn register_in(&self, devices: &mut Vec<Device>, now: i64) -> Result<()> {
        let mut me = self.device.clone();
        me.last_seen = now;
        match devices.iter_mut().find(|d| d.id == me.id) {
            Some(cur) => *cur = me,
            None => devices.push(me),
        }
        for d in devices {
            self.repo.upsert_device(d).await?;
        }
        Ok(())
    }

    /// Makes sure this device is in the local registry, so the merge publishes it once and
    /// later rounds stay quiet (a fresh `last_seen` is written only when publishing anyway).
    async fn ensure_device_registered(&self) -> Result<()> {
        if self.repo.devices().await?.iter().any(|d| d.id == self.device.id) {
            return Ok(());
        }
        let mut me = self.device.clone();
        me.last_seen = chrono::Utc::now().timestamp_millis();
        self.repo.upsert_device(&me).await
    }

    /// Registers this device inside a snapshot about to be published.
    async fn register_device(&self, snap: &mut IndexSnapshot) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        self.register_in(&mut snap.devices, now).await
    }

    /// Records the merged snapshot as the common ancestor for the next round and marks
    /// local changes as published. Expired tombstones are dropped.
    async fn finish_round(&self, snap: &IndexSnapshot) -> Result<()> {
        let json = String::from_utf8(snap.to_json()?).map_err(|_| RustDriveError::Other("snapshot not utf8".into()))?;
        self.repo.set_sync_base(&SyncBase { remote_revision: snap.revision, json }).await?;
        if let Ok(max) = self.repo.unsynced_changes().await.map(|c| c.last().map(|r| r.seq).unwrap_or(0)) {
            self.repo.mark_changes_synced(max).await?;
        }
        self.repo.purge_tombstones(chrono::Utc::now().timestamp_millis() - crate::snapshot::TOMBSTONE_TTL_MS).await?;
        Ok(())
    }

    /// Publishes `snap` as the new remote index and removes the superseded blob.
    async fn publish(&self, snap: &IndexSnapshot, _previous: Option<&IndexSnapshot>) -> Result<()> {
        let old = self.store.provider().find_latest_tagged(INDEX_TAG).await.ok().flatten();
        let bytes = self.serialize(snap)?;
        let new_part = self.store.provider().put_blob(&bytes, &format!("rustidrive-index-r{}.json", snap.revision), INDEX_TAG).await?;
        if let Some(old) = old {
            if old.id != new_part.id {
                if let Ok(Some(latest)) = self.store.provider().find_latest_tagged(INDEX_TAG).await {
                    if latest.id == new_part.id {
                        let _ = self.store.provider().delete_parts(&[old]).await;
                    }
                }
            }
        }
        Ok(())
    }

    /// Rebuilds the local index from the remote snapshot (recovery from a corrupted index).
    pub async fn rebuild_from_remote(&self) -> Result<SyncReport> {
        let remote = self.fetch_remote().await?.ok_or_else(|| RustDriveError::NotFound("no remote index found".into()))?;
        self.repo.replace_index(&[]).await?;
        let mut sorted = remote.entries.clone();
        sorted.sort_by_key(|e| e.path.matches('/').count());
        for e in sorted.iter().filter(|e| !e.deleted) {
            self.upsert_from_entry(e).await?;
        }
        let mut snap = remote.clone();
        snap.generated_by = self.device.id.clone();
        self.finish_round(&snap).await?;
        Ok(SyncReport { revision: remote.revision, applied: sorted.len() as u32, remote_found: true, started_at: chrono::Utc::now().timestamp_millis(), finished_at: chrono::Utc::now().timestamp_millis(), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_metadata_store::SqliteRepository;
    use rustidrive_storage_engine::memory::MemoryProvider;
    use rustidrive_storage_engine::StorageProvider;

    struct Ctx {
        repo: Arc<SqliteRepository>,
        store: Arc<ObjectStore>,
        provider: Arc<MemoryProvider>,
    }

    fn ctx() -> Ctx {
        let provider = Arc::new(MemoryProvider::new());
        Ctx { repo: Arc::new(SqliteRepository::in_memory().unwrap()), store: Arc::new(ObjectStore::new(provider.clone())), provider }
    }

    fn device(id: &str) -> Device {
        Device { id: id.into(), name: id.into(), os: "test".into(), created_at: 0, last_seen: 0, removed: false, session_hint: String::new() }
    }

    fn engine(c: &Ctx, id: &str) -> SyncEngine {
        SyncEngine::new(c.repo.clone(), c.store.clone(), Arc::new(|| None), device(id))
    }

    async fn mkfile(c: &Ctx, path: &str, size: u64) -> Node {
        let mut n = c.repo.resolve(path).await.unwrap();
        if n.is_none() {
            let parent = rustidrive_metadata_store::parent_path(path);
            let p = c.repo.resolve(&parent).await.unwrap().unwrap();
            let mut f = Node::new_folder(Some(p.id), &rustidrive_metadata_store::base_name(path), "a");
            f.kind = NodeKind::File;
            f.size = size;
            n = Some(c.repo.insert_node(&f).await.unwrap());
        }
        let mut n = n.unwrap();
        let data = vec![0u8; size as usize];
        let mut src = data.as_slice();
        let m = c.store.put_stream(&mut src, size, "f", None, MIN_PART, None, None, None).await.unwrap();
        c.repo.set_manifest(n.id, &m, Some("cs".into()), size, "a").await.unwrap();
        c.repo.node_by_id(n.id).await.unwrap().unwrap()
    }
    const MIN_PART: u64 = rustidrive_storage_engine::object::MIN_PART_BYTES;

    #[tokio::test]
    async fn two_devices_converge() {
        let c1 = ctx();
        let e1 = engine(&c1, "d1");
        // d1 creates a file and publishes.
        let root = c1.repo.resolve("/").await.unwrap().unwrap();
        let docs = c1.repo.insert_node(&Node::new_folder(Some(root.id), "Docs", "d1")).await.unwrap();
        assert!(docs.id > 0);
        mkfile(&c1, "/Docs/a.txt", 1000).await;
        let r1 = e1.run().await.unwrap();
        assert!(r1.published);

        // d2 shares the provider but has an empty local index.
        let c2 = Ctx { repo: Arc::new(SqliteRepository::in_memory().unwrap()), store: c1.store.clone(), provider: c1.provider.clone() };
        let e2 = engine(&c2, "d2");
        let r2 = e2.run().await.unwrap();
        assert_eq!(r2.applied, 2);
        let got = c2.repo.resolve("/Docs/a.txt").await.unwrap().unwrap();
        assert_eq!(got.size, 1000);
        assert_eq!(c2.repo.devices().await.unwrap().len(), 2);
        let _ = c2.provider;
    }

    #[tokio::test]
    async fn conflict_creates_copy_on_both_sides() {
        let c1 = ctx();
        let e1 = engine(&c1, "d1");
        let root = c1.repo.resolve("/").await.unwrap().unwrap();
        c1.repo.insert_node(&Node::new_folder(Some(root.id), "Docs", "d1")).await.unwrap();
        mkfile(&c1, "/Docs/a.txt", 100).await;
        e1.run().await.unwrap();

        let c2 = Ctx { repo: Arc::new(SqliteRepository::in_memory().unwrap()), store: c1.store.clone(), provider: c1.provider.clone() };
        let e2 = engine(&c2, "d2");
        e2.run().await.unwrap();

        // Both edit the file offline.
        let n1 = c1.repo.resolve("/Docs/a.txt").await.unwrap().unwrap();
        let mut big = vec![0u8; 5000];
        let mut src = big.as_slice();
        let m1 = c1.store.put_stream(&mut src, 5000, "f", None, MIN_PART, None, None, None).await.unwrap();
        c1.repo.set_manifest(n1.id, &m1, None, 5000, "d1").await.unwrap();
        let n2 = c2.repo.resolve("/Docs/a.txt").await.unwrap().unwrap();
        big = vec![1u8; 6000];
        let mut src2 = big.as_slice();
        let m2 = c2.store.put_stream(&mut src2, 6000, "f", None, MIN_PART, None, None, None).await.unwrap();
        c2.repo.set_manifest(n2.id, &m2, None, 6000, "d2").await.unwrap();

        e2.run().await.unwrap(); // d2 publishes its change
        let r1 = e1.run().await.unwrap(); // d1 sees d2's edit while having its own
        assert_eq!(r1.conflicts, 1);
        let kids = c1.repo.children(c1.repo.resolve("/Docs").await.unwrap().unwrap().id).await.unwrap();
        assert_eq!(kids.len(), 2);
        assert!(kids.iter().any(|k| k.name.starts_with("a (conflict from d2 at ")));
        // d1's own content is still at the original path.
        assert_eq!(c1.repo.resolve("/Docs/a.txt").await.unwrap().unwrap().size, 5000);
        // After d2 syncs again it receives the conflict copy (holding its own content) and
        // d1's canonical version at the original path, so both devices converge.
        let r2 = e2.run().await.unwrap();
        assert_eq!(r2.applied, 2);
        assert_eq!(r2.conflicts, 0);
        let kids2 = c2.repo.children(c2.repo.resolve("/Docs").await.unwrap().unwrap().id).await.unwrap();
        assert_eq!(kids2.len(), 2);
    }

    #[tokio::test]
    async fn rebuild_from_remote_recovers_index() {
        let c1 = ctx();
        let e1 = engine(&c1, "d1");
        let root = c1.repo.resolve("/").await.unwrap().unwrap();
        c1.repo.insert_node(&Node::new_folder(Some(root.id), "Docs", "d1")).await.unwrap();
        mkfile(&c1, "/Docs/a.txt", 10).await;
        e1.run().await.unwrap();
        // Corrupt: wipe the index.
        c1.repo.replace_index(&[]).await.unwrap();
        assert!(c1.repo.resolve("/Docs").await.unwrap().is_none());
        let r = e1.rebuild_from_remote().await.unwrap();
        assert_eq!(r.applied, 2);
        assert_eq!(c1.repo.resolve("/Docs/a.txt").await.unwrap().unwrap().size, 10);
    }

    #[tokio::test]
    async fn remote_deletion_propagates() {
        let c1 = ctx();
        let e1 = engine(&c1, "d1");
        let root = c1.repo.resolve("/").await.unwrap().unwrap();
        c1.repo.insert_node(&Node::new_folder(Some(root.id), "Docs", "d1")).await.unwrap();
        let f = mkfile(&c1, "/Docs/a.txt", 10).await;
        e1.run().await.unwrap();
        let c2 = Ctx { repo: Arc::new(SqliteRepository::in_memory().unwrap()), store: c1.store.clone(), provider: c1.provider.clone() };
        let e2 = engine(&c2, "d2");
        e2.run().await.unwrap();
        assert!(c2.repo.resolve("/Docs/a.txt").await.unwrap().is_some());
        c1.repo.set_deleted(f.id, chrono::Utc::now().timestamp_millis(), "d1").await.unwrap();
        e1.run().await.unwrap();
        let r2 = e2.run().await.unwrap();
        assert_eq!(r2.deleted, 1);
        assert!(c2.repo.resolve("/Docs/a.txt").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn encrypted_index_requires_unlocked_vault() {
        let key = MasterKey::generate();
        let c1 = ctx();
        let k = key.clone();
        let e1 = SyncEngine::new(c1.repo.clone(), c1.store.clone(), Arc::new(move || Some(k.clone())), device("d1"));
        let root = c1.repo.resolve("/").await.unwrap().unwrap();
        c1.repo.insert_node(&Node::new_folder(Some(root.id), "Secret", "d1")).await.unwrap();
        e1.run().await.unwrap();
        // The stored blob must not contain the plaintext folder name.
        let part = c1.provider.find_latest_tagged(INDEX_TAG).await.unwrap().unwrap();
        let raw = c1.provider.get_blob(&part).await.unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!raw.windows(6).any(|w| w == b"Secret"));
        // A locked device cannot read it.
        let locked = SyncEngine::new(c1.repo.clone(), c1.store.clone(), Arc::new(|| None), device("d2"));
        assert!(matches!(locked.fetch_remote().await, Err(RustDriveError::VaultLocked)));
        // An unlocked device can.
        let k2 = key.clone();
        let open = SyncEngine::new(c1.repo.clone(), c1.store.clone(), Arc::new(move || Some(k2.clone())), device("d3"));
        assert!(open.fetch_remote().await.unwrap().is_some());
    }
}

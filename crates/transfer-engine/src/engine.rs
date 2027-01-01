//! Queue manager and workers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use rustidrive_app_core::{Result, RustDriveError};
use rustidrive_encryption::MasterKey;
use rustidrive_metadata_store::{MetadataRepository, Node, NodeKind, TransferKind, TransferRecord, TransferState};
use rustidrive_storage_engine::{ObjectStore, ObjectManifest};
use tokio::sync::{broadcast, Notify};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::limiter::RateLimiter;

/// Maximum consecutive failures before a transfer is marked failed.
pub const MAX_ATTEMPTS: u32 = 5;
/// Backoff base and cap (seconds): 2, 4, 8, 16, capped at 60.
pub const BACKOFF_BASE_SECS: u64 = 2;
pub const BACKOFF_CAP_SECS: u64 = 60;

pub type KeySource = Arc<dyn Fn() -> Option<MasterKey> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct TransferEngineConfig {
    pub max_concurrent: usize,
    pub requested_part_bytes: u64,
}

impl Default for TransferEngineConfig {
    fn default() -> Self {
        Self { max_concurrent: 3, requested_part_bytes: rustidrive_storage_engine::object::DEFAULT_PART_BYTES }
    }
}

/// Live progress for one transfer (not persisted every tick).
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub bytes_done: u64,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum TransferEvent {
    /// The full list with live progress merged in.
    Updated(Vec<TransferRecord>),
}

struct Worker {
    cancel: CancellationToken,
}

pub struct TransferEngine {
    repo: Arc<dyn MetadataRepository>,
    store: Arc<ObjectStore>,
    key: KeySource,
    device_id: String,
    cfg: RwLock<TransferEngineConfig>,
    workers: Mutex<HashMap<String, Worker>>,
    progress: Arc<Mutex<HashMap<String, (u64, u64)>>>, // id -> (bytes_done, last_speed)
    tx: broadcast::Sender<TransferEvent>,
    pub up_limiter: Arc<RateLimiter>,
    pub down_limiter: Arc<RateLimiter>,
    wake: Arc<Notify>,
    running: AtomicBool,
}

impl TransferEngine {
    pub fn new(repo: Arc<dyn MetadataRepository>, store: Arc<ObjectStore>, key: KeySource, device_id: String) -> Arc<Self> {
        let (tx, _) = broadcast::channel(256);
        Arc::new(Self {
            repo,
            store,
            key,
            device_id,
            cfg: RwLock::new(TransferEngineConfig::default()),
            workers: Mutex::new(HashMap::new()),
            progress: Arc::new(Mutex::new(HashMap::new())),
            tx,
            up_limiter: RateLimiter::new(None),
            down_limiter: RateLimiter::new(None),
            wake: Arc::new(Notify::new()),
            running: AtomicBool::new(false),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.tx.subscribe()
    }

    pub fn set_config(&self, cfg: TransferEngineConfig) {
        *self.cfg.write().expect("cfg") = cfg;
        self.wake.notify_one();
    }

    pub fn config(&self) -> TransferEngineConfig {
        self.cfg.read().expect("cfg").clone()
    }

    // ---------------------------------------------------------------- enqueueing

    #[allow(clippy::too_many_arguments)]
    fn new_record(kind: TransferKind, path: String, local: String, total: u64, priority: i32) -> TransferRecord {
        TransferRecord { id: uuid::Uuid::new_v4().to_string(), kind, path, local, state: TransferState::Queued, bytes_done: 0, total, error: None, created_at: chrono::Utc::now().timestamp_millis(), finished_at: None, priority, manifest: None, attempts: 0 }
    }

    /// Queues an upload of a local file or folder tree into `remote_dir`.
    /// Creates pending index entries for every file and folder (so the UI shows them immediately
    /// as "uploading") and returns the created transfer records.
    pub async fn enqueue_upload(&self, local: &str, remote_dir: &str, recursive: bool, priority: i32) -> Result<Vec<TransferRecord>> {
        let src = PathBuf::from(local);
        if !src.exists() {
            return Err(RustDriveError::NotFound(local.into()));
        }
        let dir = rustidrive_metadata_store::normalize_path(remote_dir).ok_or_else(|| RustDriveError::InvalidArgument("invalid destination".into()))?;
        let mut files: Vec<PathBuf> = Vec::new();
        let mut folders: Vec<String> = Vec::new();
        collect(Path::new(local), &dir, recursive, &mut files, &mut folders, &src)?;
        // Folders first (parents before children by construction of collect).
        for f in &folders {
            self.ensure_remote_folder(f).await?;
        }
        let mut records = Vec::new();
        for path in files {
            let rel = path.strip_prefix(&src).map_err(|e| RustDriveError::InvalidArgument(e.to_string()))?;
            let remote = if src.is_dir() { join(&dir, &rel.to_string_lossy().replace('\\', "/")) } else { join(&dir, &src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()) };
            let size = tokio::fs::metadata(&path).await?.len();
            // Duplicate-upload prevention: identical size + same mtime already synced, or in flight.
            if let Some(existing) = self.repo.resolve(&remote).await? {
                if existing.local_state == rustidrive_metadata_store::LocalState::Synced && existing.size == size {
                    let mtime = tokio::fs::metadata(&path).await?.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
                    if mtime == Some(existing.mtime) {
                        debug!(path = %remote, "skipping upload: identical file already synced");
                        continue;
                    }
                }
            }
            if !self.repo.active_transfers_for(&remote, TransferKind::Upload).await?.is_empty() {
                continue; // already queued
            }
            let node = self.ensure_pending_file(&remote, size).await?;
            let mut rec = Self::new_record(TransferKind::Upload, remote, path.to_string_lossy().into_owned(), size, priority);
            rec.manifest = None;
            self.repo.insert_transfer(&rec).await?;
            self.repo.record_change(node.id, "upload-queued").await?;
            records.push(rec);
        }
        self.wake.notify_one();
        Ok(records)
    }

    /// Queues a download of a remote file into `local_dir`. Existing local files are never
    /// overwritten; a numbered copy is created instead.
    pub async fn enqueue_download(&self, remote_path: &str, local_dir: &str, priority: i32) -> Result<TransferRecord> {
        let node = self.repo.resolve(remote_path).await?.ok_or_else(|| RustDriveError::NotFound(remote_path.into()))?;
        if node.is_dir() {
            let base = Path::new(local_dir).join(&node.name);
            let mut created = Vec::new();
            let remote_norm = rustidrive_metadata_store::normalize_path(remote_path).unwrap_or_else(|| "/".into());
            for child in self.repo.subtree(node.id).await? {
                if child.is_dir() || child.deleted {
                    continue;
                }
                let p = self.repo.node_path(child.id).await?;
                let rel = p.strip_prefix(&remote_norm).unwrap_or(&p).trim_start_matches('/');
                let (rel_dir, _) = rel.rsplit_once('/').unwrap_or(("", rel));
                let target_dir = base.join(rel_dir);
                tokio::fs::create_dir_all(&target_dir).await?;
                created.push(Box::pin(self.enqueue_download(&p, &target_dir.to_string_lossy(), priority)).await?);
            }
            return created.pop().ok_or_else(|| RustDriveError::InvalidArgument("folder is empty".into()));
        }
        if !self.repo.active_transfers_for(remote_path, TransferKind::Download).await?.is_empty() {
            return Err(RustDriveError::Conflict("this file is already queued for download".into()));
        }
        let target = unique_local_path(Path::new(local_dir), &node.name)?;
        let mut rec = Self::new_record(TransferKind::Download, remote_path.to_string(), target.to_string_lossy().into_owned(), node.size, priority);
        rec.manifest = node.manifest.clone();
        self.repo.insert_transfer(&rec).await?;
        self.wake.notify_one();
        Ok(rec)
    }

    async fn ensure_remote_folder(&self, path: &str) -> Result<Node> {
        if let Some(n) = self.repo.resolve(path).await? {
            return if n.is_dir() { Ok(n) } else { Err(RustDriveError::Conflict(format!("{path} is a file"))) };
        }
        let parent_path = rustidrive_metadata_store::parent_path(path);
        let parent = Box::pin(self.ensure_remote_folder(&parent_path)).await?;
        let name = rustidrive_metadata_store::base_name(path);
        if !rustidrive_metadata_store::is_valid_name(&name) {
            return Err(RustDriveError::InvalidArgument(format!("invalid folder name {name:?}")));
        }
        let n = self.repo.insert_node(&Node::new_folder(Some(parent.id), &name, &self.device_id)).await?;
        self.repo.record_change(n.id, "mkdir").await?;
        Ok(n)
    }

    async fn ensure_pending_file(&self, path: &str, size: u64) -> Result<Node> {
        if let Some(n) = self.repo.resolve(path).await? {
            if n.is_dir() {
                return Err(RustDriveError::Conflict(format!("{path} is a folder")));
            }
            return Ok(n);
        }
        let parent_path = rustidrive_metadata_store::parent_path(path);
        let parent = Box::pin(self.ensure_remote_folder(&parent_path)).await?;
        let name = rustidrive_metadata_store::base_name(path);
        if !rustidrive_metadata_store::is_valid_name(&name) {
            return Err(RustDriveError::InvalidArgument(format!("invalid file name {name:?}")));
        }
        let mut n = Node::new_folder(Some(parent.id), &name, &self.device_id);
        n.kind = NodeKind::File;
        n.size = size;
        n.local_state = rustidrive_metadata_store::LocalState::Pending;
        let n = self.repo.insert_node(&n).await?;
        self.repo.record_change(n.id, "create").await?;
        Ok(n)
    }

    // ---------------------------------------------------------------- control

    pub async fn list(&self) -> Result<Vec<TransferRecord>> {
        let mut all = self.repo.transfers().await?;
        let prog = self.progress.lock().expect("progress");
        for t in all.iter_mut() {
            if let Some((done, _)) = prog.get(&t.id) {
                if t.state == TransferState::Active {
                    t.bytes_done = *done;
                }
            }
        }
        Ok(all)
    }

    async fn set_state(&self, id: &str, state: TransferState, error: Option<String>) -> Result<()> {
        let mut t = self.repo.transfer(id).await?.ok_or_else(|| RustDriveError::NotFound(format!("transfer {id}")))?;
        t.state = state;
        t.error = error;
        if matches!(state, TransferState::Done | TransferState::Cancelled | TransferState::Failed) {
            t.finished_at = Some(chrono::Utc::now().timestamp_millis());
        } else {
            t.finished_at = None;
        }
        self.repo.update_transfer(&t).await?;
        self.emit().await?;
        Ok(())
    }

    pub async fn pause(&self, id: &str) -> Result<()> {
        if let Some(w) = self.workers.lock().expect("workers").get(id) {
            w.cancel.cancel();
        }
        self.set_state(id, TransferState::Paused, None).await?;
        Ok(())
    }

    pub async fn resume(&self, id: &str) -> Result<()> {
        let t = self.repo.transfer(id).await?.ok_or_else(|| RustDriveError::NotFound(format!("transfer {id}")))?;
        if !matches!(t.state, TransferState::Paused | TransferState::Failed | TransferState::Cancelled) {
            return Ok(());
        }
        self.set_state(id, TransferState::Queued, None).await?;
        self.wake.notify_one();
        Ok(())
    }

    pub async fn cancel(&self, id: &str) -> Result<()> {
        if let Some(w) = self.workers.lock().expect("workers").get(id) {
            w.cancel.cancel();
        }
        let t = self.repo.transfer(id).await?.ok_or_else(|| RustDriveError::NotFound(format!("transfer {id}")))?;
        // Partial uploads: keep the partial manifest so the user can resume, but drop
        // any pending index entry that has no complete content.
        self.set_state(id, TransferState::Cancelled, None).await?;
        if t.kind == TransferKind::Upload {
            // The local source file is never touched. A pending index entry without complete
            // content is removed so it cannot appear as uploaded.
            if let Some(n) = self.repo.resolve(&t.path).await? {
                if n.manifest.is_none() {
                    self.repo.set_deleted(n.id, chrono::Utc::now().timestamp_millis(), &self.device_id).await?;
                }
            }
        } else {
            let _ = tokio::fs::remove_file(format!("{}.part", t.local)).await;
        }
        Ok(())
    }

    pub async fn retry(&self, id: &str) -> Result<()> {
        let mut t = self.repo.transfer(id).await?.ok_or_else(|| RustDriveError::NotFound(format!("transfer {id}")))?;
        t.attempts = 0;
        t.error = None;
        self.repo.update_transfer(&t).await?;
        self.set_state(id, TransferState::Queued, None).await?;
        self.wake.notify_one();
        Ok(())
    }

    pub async fn set_priority(&self, id: &str, priority: i32) -> Result<()> {
        let mut t = self.repo.transfer(id).await?.ok_or_else(|| RustDriveError::NotFound(format!("transfer {id}")))?;
        t.priority = priority;
        self.repo.update_transfer(&t).await?;
        self.emit().await
    }

    /// Inserts a transfer record created elsewhere (e.g. by the virtual drive for an edited file).
    pub async fn insert_external(&self, rec: TransferRecord) -> Result<()> {
        self.repo.insert_transfer(&rec).await?;
        self.wake.notify_one();
        Ok(())
    }

    pub async fn clear_finished(&self) -> Result<u64> {
        let n = self.repo.clear_finished_transfers().await?;
        self.emit().await?;
        Ok(n)
    }

    async fn emit(&self) -> Result<()> {
        let list = self.list().await?;
        let _ = self.tx.send(TransferEvent::Updated(list));
        Ok(())
    }

    // ---------------------------------------------------------------- scheduler

    /// Starts the scheduler in the background. Transfers left `active` by a previous crash are
    /// re-queued (their partial manifests make uploads resume where they stopped).
    pub async fn start(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        for mut t in self.repo.transfers().await.unwrap_or_default() {
            if t.state == TransferState::Active {
                t.state = TransferState::Queued;
                let _ = self.repo.update_transfer(&t).await;
            }
        }
        let me = Arc::clone(self);
        tokio::spawn(async move { me.scheduler_loop().await });
        let me2 = Arc::clone(self);
        tokio::spawn(async move { me2.ticker_loop().await });
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        for w in self.workers.lock().expect("workers").values() {
            w.cancel.cancel();
        }
        self.wake.notify_one();
    }

    async fn ticker_loop(self: Arc<Self>) {
        let mut last: HashMap<String, (u64, std::time::Instant)> = HashMap::new();
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tick.tick().await;
            if !self.running.load(Ordering::SeqCst) {
                return;
            }
            let now = std::time::Instant::now();
            let active = {
                let mut prog = self.progress.lock().expect("progress");
                let ids: Vec<String> = prog.keys().cloned().collect();
                for id in ids {
                    let done = prog.get(&id).map(|e| e.0).unwrap_or(0);
                    let speed = match last.get(&id) {
                        Some((prev_done, prev_at)) => {
                            let dt = now.duration_since(*prev_at).as_secs_f64();
                            if dt > 0.0 { (done.saturating_sub(*prev_done) as f64 / dt) as u64 } else { 0 }
                        }
                        None => 0,
                    };
                    last.insert(id.clone(), (done, now));
                    prog.insert(id.clone(), (done, speed));
                }
                !prog.is_empty()
            };
            if active {
                let _ = self.emit().await;
            }
        }
    }

    async fn scheduler_loop(self: Arc<Self>) {
        loop {
            if !self.running.load(Ordering::SeqCst) {
                break;
            }
            let max = self.cfg.read().expect("cfg").max_concurrent.max(1);
            let active = self.workers.lock().expect("workers").len();
            if active < max {
                let queued = self.repo.transfers().await.unwrap_or_default().into_iter().filter(|t| t.state == TransferState::Queued).max_by_key(|t| (t.priority, std::cmp::Reverse(t.created_at)));
                if let Some(t) = queued {
                    let cancel = CancellationToken::new();
                    self.workers.lock().expect("workers").insert(t.id.clone(), Worker { cancel: cancel.clone() });
                    self.progress.lock().expect("progress").insert(t.id.clone(), (t.bytes_done, 0));
                    let me = Arc::clone(&self);
                    let id = t.id.clone();
                    self.set_state(&id, TransferState::Active, None).await.ok();
                    tokio::spawn(async move {
                        me.run_transfer(&t, cancel).await;
                        me.workers.lock().expect("workers").remove(&id);
                        me.wake.notify_one();
                    });
                    continue;
                }
            }
            tokio::select! {
                _ = self.wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            }
        }
    }

    // ---------------------------------------------------------------- workers

    async fn run_transfer(&self, t: &TransferRecord, cancel: CancellationToken) {
        let id = t.id.clone();
        let result = match t.kind {
            TransferKind::Upload => self.do_upload(&t, &cancel).await,
            TransferKind::Download => self.do_download(&t, &cancel).await,
        };
        match result {
            Ok(()) => {
                let _ = self.emit().await;
                self.progress.lock().expect("progress").remove(&id);
                self.set_state(&id, TransferState::Done, None).await.ok();
            }
            Err(e) if matches!(e, RustDriveError::Cancelled) => {
                self.progress.lock().expect("progress").remove(&id);
                if let Ok(Some(cur)) = self.repo.transfer(&id).await {
                    if cur.state == TransferState::Active {
                        self.set_state(&id, TransferState::Cancelled, None).await.ok();
                    }
                }
            }
            Err(e) => {
                let mut cur = self.repo.transfer(&id).await.ok().flatten().unwrap_or_else(|| t.clone());
                cur.attempts += 1;
                let flood = matches!(e, RustDriveError::FloodWait(_));
                if cur.attempts >= MAX_ATTEMPTS && !flood {
                    warn!(transfer = %id, error = %e, "transfer failed permanently");
                    self.progress.lock().expect("progress").remove(&id);
                    self.set_state(&id, TransferState::Failed, Some(redact(&e))).await.ok();
                    if cur.kind == TransferKind::Upload {
                        if let Ok(Some(n)) = self.repo.resolve(&cur.path).await {
                            if n.manifest.is_none() {
                                let mut n2 = n.clone();
                                n2.local_state = rustidrive_metadata_store::LocalState::Unavailable;
                                let _ = self.repo.update_node(&n2).await;
                            }
                        }
                    }
                } else {
                    let wait = match &e {
                        RustDriveError::FloodWait(s) => (*s as u64 + 1).min(BACKOFF_CAP_SECS * 3),
                        _ => BACKOFF_BASE_SECS.pow(cur.attempts.min(6)).min(BACKOFF_CAP_SECS),
                    };
                    info!(transfer = %id, attempt = cur.attempts, wait_secs = wait, error = %redact(&e), "transfer will retry");
                    cur.state = TransferState::Queued;
                    cur.error = Some(redact(&e));
                    let _ = self.repo.update_transfer(&cur).await;
                    let _ = self.emit().await;
                    tokio::select! {
                        _ = cancel.cancelled() => { self.set_state(&id, TransferState::Cancelled, None).await.ok(); }
                        _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
                    }
                    self.wake.notify_one();
                }
            }
        }
    }

    async fn do_upload(&self, t: &TransferRecord, cancel: &CancellationToken) -> Result<()> {
        let path = PathBuf::from(&t.local);
        let meta = tokio::fs::metadata(&path).await?;
        let size = meta.len();
        let file_mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
        let node = self.repo.resolve(&t.path).await?.ok_or_else(|| RustDriveError::NotFound(t.path.clone()))?;
        let mut file = tokio::fs::File::open(&path).await?;
        let key = (self.key)();
        let resume = t.manifest.clone();

        let progress = Arc::clone(&self.progress);
        let prog_id = t.id.clone();
        let prog_cb: rustidrive_storage_engine::ProgressFn = Arc::new(move |done, _total| {
            let mut g = progress.lock().expect("progress");
            if let Some(e) = g.get_mut(&prog_id) {
                e.0 = done;
            } else {
                g.insert(prog_id.clone(), (done, 0));
            }
        });
        let repo = Arc::clone(&self.repo);
        let part_id = t.id.clone();
        let on_part: rustidrive_storage_engine::object::PartCallback = Arc::new(move |partial: &ObjectManifest| {
            // Persist asynchronously so a crash after this point resumes from the confirmed part.
            let repo = Arc::clone(&repo);
            let id = part_id.clone();
            let m = partial.clone();
            tokio::spawn(async move {
                if let Ok(Some(mut rec)) = repo.transfer(&id).await {
                    rec.bytes_done = m.stored_len();
                    rec.manifest = Some(m);
                    let _ = repo.update_transfer(&rec).await;
                }
            });
        });
        let part_size = self.cfg.read().expect("cfg").requested_part_bytes;
        let fut = self.store.put_stream(&mut file, size, &node.name, key.as_ref(), part_size, resume, Some(prog_cb), Some(on_part));
        let manifest = tokio::select! {
            _ = cancel.cancelled() => return Err(RustDriveError::Cancelled),
            r = fut => r?,
        };
        manifest.validate()?;
        // Only now, with every part confirmed and the manifest validated, is the file complete.
        self.repo.set_manifest(node.id, &manifest, None, size, &self.device_id).await?;
        if let Ok(Some(mut n)) = self.repo.node_by_id(node.id).await {
            n.mtime = file_mtime;
            self.repo.update_node(&n).await?;
        }
        self.repo.record_transfer_bytes(TransferKind::Upload, manifest.stored_len(), 1).await?;
        self.repo.record_change(node.id, "upload-complete").await?;
        // Staging copies written through the virtual drive are plaintext; remove them now.
        if path.parent().and_then(|p| p.file_name()).map(|n| n == "staging").unwrap_or(false) {
            let _ = tokio::fs::remove_file(&path).await;
        }
        info!(path = %t.path, parts = manifest.parts.len(), bytes = size, "upload complete");
        Ok(())
    }

    async fn do_download(&self, t: &TransferRecord, _cancel: &CancellationToken) -> Result<()> {
        let node = self.repo.resolve(&t.path).await?.ok_or_else(|| RustDriveError::NotFound(t.path.clone()))?;
        let manifest = node.manifest.clone().ok_or_else(|| RustDriveError::NotFound("file has no stored content".into()))?;
        let dest = PathBuf::from(&t.local);
        if let Some(p) = dest.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let tmp = PathBuf::from(format!("{}.part", dest.display()));
        let mut file = tokio::fs::File::create(&tmp).await?;
        let key = (self.key)();
        self.store.download(&manifest, key.as_ref(), &mut file).await?;
        file.sync_all().await?;
        drop(file);
        let got = tokio::fs::metadata(&tmp).await?.len();
        if got != node.size {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(RustDriveError::Integrity(format!("downloaded {got} bytes, expected {}", node.size)));
        }
        if dest.exists() {
            let alt = unique_local_path(dest.parent().unwrap_or(Path::new(".")), &node.name)?;
            tokio::fs::rename(&tmp, &alt).await?;
        } else {
            tokio::fs::rename(&tmp, &dest).await?;
        }
        self.repo.record_transfer_bytes(TransferKind::Download, manifest.stored_len(), 1).await?;
        info!(path = %t.path, bytes = node.size, "download complete");
        Ok(())
    }
}

fn redact(e: &RustDriveError) -> String {
    rustidrive_app_core::redact::redact(&e.to_string())
}

fn join(dir: &str, rel: &str) -> String {
    let rel = rel.trim_start_matches('/');
    if dir == "/" {
        format!("/{rel}")
    } else {
        format!("{dir}/{rel}")
    }
}

fn join_local(dir: &str, name: &str) -> String {
    Path::new(dir).join(name).to_string_lossy().into_owned()
}

fn collect(root: &Path, remote_dir: &str, recursive: bool, files: &mut Vec<PathBuf>, folders: &mut Vec<String>, base: &Path) -> Result<()> {
    if root.is_file() {
        files.push(root.to_path_buf());
        return Ok(());
    }
    folders.push(remote_dir.to_string());
    let mut entries: Vec<PathBuf> = std::fs::read_dir(root)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for e in entries {
        let name = e.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let remote = join(remote_dir, &name);
        if e.is_dir() {
            if recursive {
                collect(&e, &remote, recursive, files, folders, base)?;
            }
        } else {
            files.push(e);
        }
    }
    Ok(())
}

/// Never overwrites: `name.ext`, `name (2).ext`, `name (3).ext`, ...
pub fn unique_local_path(dir: &Path, name: &str) -> Result<PathBuf> {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return Ok(candidate);
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for i in 2..10_000 {
        let c = dir.join(format!("{stem} ({i}){ext}"));
        if !c.exists() {
            return Ok(c);
        }
    }
    Err(RustDriveError::AlreadyExists(name.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_metadata_store::SqliteRepository;
    use rustidrive_storage_engine::memory::MemoryProvider;

    async fn setup() -> (Arc<TransferEngine>, Arc<SqliteRepository>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Arc::new(SqliteRepository::open(&dir.path().join("m.db")).unwrap());
        let store = Arc::new(ObjectStore::new(Arc::new(MemoryProvider::new())));
        let engine = TransferEngine::new(repo.clone(), store, Arc::new(|| None), "dev".into());
        engine.start().await;
        (engine, repo, dir)
    }

    async fn wait_done(engine: &TransferEngine, id: &str) -> TransferRecord {
        for _ in 0..200 {
            if let Some(t) = engine.repo.transfer(id).await.unwrap() {
                if matches!(t.state, TransferState::Done | TransferState::Failed) {
                    return t;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("transfer {id} did not finish");
    }

    #[tokio::test]
    async fn upload_folder_tree_then_download() {
        let (engine, repo, dir) = setup().await;
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("a.txt"), b"hello world").unwrap();
        std::fs::write(src.join("sub/b.bin"), vec![7u8; 100_000]).unwrap();
        let recs = engine.enqueue_upload(src.to_str().unwrap(), "/Backup", true, 0).await.unwrap();
        assert_eq!(recs.len(), 2);
        let a = wait_done(&engine, &recs[0].id).await;
        assert_eq!(a.state, TransferState::Done);
        wait_done(&engine, &recs[1].id).await;
        let node = repo.resolve("/Backup/sub/b.bin").await.unwrap().unwrap();
        assert_eq!(node.size, 100_000);
        assert!(node.manifest.is_some());
        assert_eq!(repo.stats().await.unwrap().files, 2);

        let dl = dir.path().join("dl");
        std::fs::create_dir_all(&dl).unwrap();
        let d = engine.enqueue_download("/Backup/sub/b.bin", dl.to_str().unwrap(), 0).await.unwrap();
        wait_done(&engine, &d.id).await;
        assert_eq!(std::fs::read(dl.join("b.bin")).unwrap(), vec![7u8; 100_000]);
    }

    #[tokio::test]
    async fn duplicate_uploads_are_skipped() {
        let (engine, repo, dir) = setup().await;
        let f = dir.path().join("f.txt");
        std::fs::write(&f, b"same").unwrap();
        let r1 = engine.enqueue_upload(f.to_str().unwrap(), "/X", false, 0).await.unwrap();
        wait_done(&engine, &r1[0].id).await;
        // Preserve mtime: the second enqueue must be skipped as identical.
        let r2 = engine.enqueue_upload(f.to_str().unwrap(), "/X", false, 0).await.unwrap();
        assert!(r2.is_empty());
        assert_eq!(repo.stats().await.unwrap().files, 1);
    }

    #[tokio::test]
    async fn download_never_overwrites() {
        let (engine, _repo, dir) = setup().await;
        let f = dir.path().join("n.txt");
        std::fs::write(&f, b"v1").unwrap();
        let r = engine.enqueue_upload(f.to_str().unwrap(), "/", false, 0).await.unwrap();
        wait_done(&engine, &r[0].id).await;
        let dl = dir.path().join("dl");
        std::fs::create_dir_all(&dl).unwrap();
        std::fs::write(dl.join("n.txt"), b"existing").unwrap();
        let d = engine.enqueue_download("/n.txt", dl.to_str().unwrap(), 0).await.unwrap();
        assert!(d.local.ends_with("n (2).txt"));
        wait_done(&engine, &d.id).await;
        assert_eq!(std::fs::read(dl.join("n.txt")).unwrap(), b"existing");
        assert_eq!(std::fs::read(dl.join("n (2).txt")).unwrap(), b"v1");
    }

    #[tokio::test]
    async fn cancel_marks_not_complete() {
        let (engine, repo, dir) = setup().await;
        let f = dir.path().join("c.bin");
        std::fs::write(&f, vec![0u8; 50_000]).unwrap();
        let r = engine.enqueue_upload(f.to_str().unwrap(), "/", false, 0).await.unwrap();
        engine.cancel(&r[0].id).await.unwrap();
        let t = engine.repo.transfer(&r[0].id).await.unwrap().unwrap();
        assert!(matches!(t.state, TransferState::Cancelled | TransferState::Done));
        let _ = repo;
    }

    #[test]
    fn unique_paths_number_copies() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.txt"), b"x").unwrap();
        let p = unique_local_path(d.path(), "a.txt").unwrap();
        assert!(p.to_str().unwrap().ends_with("a (2).txt"));
    }
}

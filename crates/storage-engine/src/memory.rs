//! In-memory provider used by unit and integration tests. Fully thread-safe, supports
//! resume states, tagged blobs and range reads. Never used outside tests and diagnostics.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rustidrive_app_core::{Result, RustDriveError};
use tokio::io::AsyncRead;

use crate::provider::{checksum, verify, Capabilities, HealthStatus, PartProgress, StorageProvider, StoredPart};

#[derive(Default)]
struct Inner {
    blobs: HashMap<String, Vec<u8>>,
    tags: Vec<(String, u64, String)>, // tag, order, id
    seq: u64,
    fail_next_range: bool,
}

/// Provider storing everything in process memory.
#[derive(Clone, Default)]
pub struct MemoryProvider {
    inner: Arc<Mutex<Inner>>,
    max_part: u64,
    range_calls: Arc<AtomicU64>,
}

impl MemoryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_max_part(max_part: u64) -> Self {
        Self { inner: Arc::new(Mutex::new(Inner::default())), max_part, range_calls: Arc::new(AtomicU64::new(0)) }
    }

    pub fn blob_count(&self) -> usize {
        self.inner.lock().unwrap().blobs.len()
    }

    pub fn range_calls(&self) -> u64 {
        self.range_calls.load(Ordering::SeqCst)
    }

    /// Makes the next `get_range` return an integrity error (simulates remote corruption).
    pub fn corrupt_next_range(&self) {
        self.inner.lock().unwrap().fail_next_range = true;
    }

    pub fn snapshot(&self) -> HashMap<String, Vec<u8>> {
        self.inner.lock().unwrap().blobs.clone()
    }
}

#[async_trait]
impl StorageProvider for MemoryProvider {
    fn name(&self) -> &'static str {
        "memory"
    }

    async fn capabilities(&self) -> Result<Capabilities> {
        Ok(Capabilities {
            max_part_bytes: self.max_part,
            premium: false,
            note: "In-memory test provider".into(),
            stream_chunk_bytes: 512 * 1024,
            range_reads: true,
        })
    }

    async fn put_blob(&self, data: &[u8], _name: &str, tag: &str) -> Result<StoredPart> {
        let mut g = self.inner.lock().unwrap();
        g.seq += 1;
        let seq = g.seq;
        let id = format!("mem-{seq}");
        g.tags.push((tag.to_string(), seq, id.clone()));
        g.blobs.insert(id.clone(), data.to_vec());
        Ok(StoredPart { provider: "memory".into(), id, access: Default::default(), size: data.len() as u64, checksum: Some(checksum(data)) })
    }

    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>> {
        let g = self.inner.lock().unwrap();
        let d = g.blobs.get(&part.id).cloned().ok_or_else(|| RustDriveError::NotFound(part.id.clone()))?;
        drop(g);
        verify(part, &d)?;
        Ok(d)
    }

    async fn put_part_stream(
        &self,
        data: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        _name: &str,
        resume_state: Option<serde_json::Value>,
        progress: Option<PartProgress>,
    ) -> Result<(StoredPart, Option<serde_json::Value>)> {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::with_capacity(size as usize);
        data.take(size).read_to_end(&mut buf).await?;
        if buf.len() as u64 != size {
            return Err(RustDriveError::Provider(format!("short read: {} of {size}", buf.len())));
        }
        if let Some(p) = &progress {
            p(size, size);
        }
        let _ = resume_state;
        let mut g = self.inner.lock().unwrap();
        g.seq += 1;
        let id = format!("mem-{}", g.seq);
        g.blobs.insert(id.clone(), buf.clone());
        Ok((StoredPart { provider: "memory".into(), id, access: Default::default(), size, checksum: Some(checksum(&buf)) }, None))
    }

    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>> {
        self.range_calls.fetch_add(1, Ordering::SeqCst);
        let g = self.inner.lock().unwrap();
        if g.fail_next_range {
            drop(g);
            self.inner.lock().unwrap().fail_next_range = false;
            return Err(RustDriveError::Integrity("simulated corruption".into()));
        }
        let d = g.blobs.get(&part.id).cloned().ok_or_else(|| RustDriveError::NotFound(part.id.clone()))?;
        drop(g);
        verify(part, &d)?;
        if offset > d.len() as u64 {
            return Err(RustDriveError::InvalidArgument("offset beyond part".into()));
        }
        let end = (offset + len).min(d.len() as u64);
        Ok(d[offset as usize..end as usize].to_vec())
    }

    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()> {
        let mut g = self.inner.lock().unwrap();
        for p in parts {
            g.blobs.remove(&p.id);
            g.tags.retain(|(_, _, id)| id != &p.id);
        }
        Ok(())
    }

    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>> {
        let g = self.inner.lock().unwrap();
        let mut best: Option<(u64, String, usize)> = None;
        for (t, order, id) in &g.tags {
            if t == tag {
                let size = g.blobs.get(id).map(|b| b.len()).unwrap_or(0);
                if best.as_ref().map(|b| order > &b.0).unwrap_or(true) {
                    best = Some((*order, id.clone(), size));
                }
            }
        }
        Ok(best.map(|(_, id, size)| StoredPart { provider: "memory".into(), id, access: Default::default(), size: size as u64, checksum: None }))
    }

    async fn health(&self) -> Result<HealthStatus> {
        Ok(HealthStatus { ok: true, latency_ms: Some(0), detail: "in-memory".into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blob_tag_roundtrip() {
        let p = MemoryProvider::new();
        let a = p.put_blob(b"one", "index.json", "index").await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        p.put_blob(b"two", "index.json", "index").await.unwrap();
        let latest = p.find_latest_tagged("index").await.unwrap().unwrap();
        assert_ne!(latest.id, a.id);
        assert_eq!(p.get_blob(&latest).await.unwrap(), b"two");
        assert!(p.find_latest_tagged("nope").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn range_and_corruption() {
        let p = MemoryProvider::new();
        let s = p.put_blob(&(0..100u8).collect::<Vec<_>>(), "x", "t").await.unwrap();
        assert_eq!(p.get_range(&s, 10, 5).await.unwrap(), (10..15u8).collect::<Vec<_>>());
        assert_eq!(p.get_range(&s, 90, 100).await.unwrap().len(), 10);
        p.corrupt_next_range();
        assert!(matches!(p.get_range(&s, 0, 1).await, Err(RustDriveError::Integrity(_))));
    }

    #[tokio::test]
    async fn delete_removes_tags() {
        let p = MemoryProvider::new();
        let s = p.put_blob(b"one", "x", "t").await.unwrap();
        p.delete_parts(&[s]).await.unwrap();
        assert!(p.find_latest_tagged("t").await.unwrap().is_none());
        assert_eq!(p.blob_count(), 0);
    }
}

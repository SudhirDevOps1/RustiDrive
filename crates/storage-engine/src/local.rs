//! Local-directory provider. Used by tests and available as a real alternative backend
//! ("Local folder" storage) for users who want the RustiDrive experience without a cloud
//! account, or as a staging target for backups.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use rustidrive_app_core::{paths as core_paths, Result, RustDriveError};
use tokio::io::AsyncRead;

use crate::provider::{checksum, verify, Capabilities, HealthStatus, PartProgress, StorageProvider, StoredPart};

/// Stores parts as files: `<root>/blobs/<id>` and tagged blobs as `<root>/tags/<tag>/<seq>-<id>`.
#[derive(Clone)]
pub struct LocalProvider {
    root: PathBuf,
    seq: std::sync::Arc<AtomicU64>,
}

impl LocalProvider {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(root.join("blobs"))?;
        std::fs::create_dir_all(root.join("tags"))?;
        let max = std::fs::read_dir(root.join("blobs"))?
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str().and_then(|s| s.parse::<u64>().ok()))
            .max()
            .unwrap_or(0);
        Ok(Self { root, seq: std::sync::Arc::new(AtomicU64::new(max)) })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn blob_path(&self, id: &str) -> PathBuf {
        self.root.join("blobs").join(id)
    }
}

#[async_trait]
impl StorageProvider for LocalProvider {
    fn name(&self) -> &'static str {
        "local"
    }

    async fn capabilities(&self) -> Result<Capabilities> {
        Ok(Capabilities { max_part_bytes: u64::MAX / 4, premium: false, note: "Local folder (size limited only by free disk space)".into(), stream_chunk_bytes: 1024 * 1024, range_reads: true })
    }

    async fn put_blob(&self, data: &[u8], name: &str, tag: &str) -> Result<StoredPart> {
        let id = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let id = id.to_string();
        let path = self.blob_path(&id);
        tokio::fs::write(&path, data).await?;
        let tag_dir = self.root.join("tags").join(sanitize_tag(tag));
        tokio::fs::create_dir_all(&tag_dir).await?;
        tokio::fs::write(tag_dir.join(format!("{}-{}", id, sanitize(name))), b"").await?;
        Ok(StoredPart { provider: "local".into(), id, access: Default::default(), size: data.len() as u64, checksum: Some(checksum(data)) })
    }

    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>> {
        let d = tokio::fs::read(self.blob_path(&part.id)).await.map_err(|e| RustDriveError::NotFound(format!("blob {}: {e}", part.id)))?;
        verify(part, &d)?;
        Ok(d)
    }

    async fn put_part_stream(
        &self,
        data: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        _name: &str,
        _resume_state: Option<serde_json::Value>,
        progress: Option<PartProgress>,
    ) -> Result<(StoredPart, Option<serde_json::Value>)> {
        use tokio::io::AsyncReadExt;
        let id = (self.seq.fetch_add(1, Ordering::SeqCst) + 1).to_string();
        let path = self.blob_path(&id);
        let tmp = path.with_extension("part");
        let mut file = tokio::fs::File::create(&tmp).await?;
        let mut taken = (&mut *data).take(size);
        let copied = tokio::io::copy(&mut taken, &mut file).await?;
        file.sync_all().await?;
        drop(file);
        if copied != size {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(RustDriveError::Provider(format!("short read: {copied} of {size}")));
        }
        tokio::fs::rename(&tmp, &path).await?;
        let mut hasher = blake3::Hasher::new();
        let mut f = tokio::fs::File::open(&path).await?;
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            let n = f.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        if let Some(p) = &progress {
            p(size, size);
        }
        Ok((StoredPart { provider: "local".into(), id, access: Default::default(), size, checksum: Some(hasher.finalize().to_hex().to_string()) }, None))
    }

    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        let mut f = tokio::fs::File::open(self.blob_path(&part.id)).await.map_err(|e| RustDriveError::NotFound(format!("blob {}: {e}", part.id)))?;
        f.seek(std::io::SeekFrom::Start(offset)).await?;
        let mut buf = vec![0u8; len.min(64 * 1024 * 1024) as usize];
        let n = f.read(&mut buf).await?;
        buf.truncate(n);
        if let Some(expected) = &part.checksum {
            // Verify the whole blob lazily only when the caller asked for the full range;
            // partial ranges are covered by the per-object integrity checks one level up.
            if offset == 0 && len >= part.size {
                verify(part, &buf)?;
            }
            let _ = expected;
        }
        Ok(buf)
    }

    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()> {
        for p in parts {
            let _ = tokio::fs::remove_file(self.blob_path(&p.id)).await;
            if let Ok(mut rd) = tokio::fs::read_dir(self.root.join("tags")).await {
                while let Ok(Some(e)) = rd.next_entry().await {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with(&format!("{}-", p.id)) {
                        let _ = tokio::fs::remove_file(e.path()).await;
                    }
                }
            }
        }
        Ok(())
    }

    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>> {
        let dir = self.root.join("tags").join(sanitize_tag(tag));
        let mut best: Option<(u64, String)> = None;
        if let Ok(mut rd) = tokio::fs::read_dir(&dir).await {
            while let Ok(Some(e)) = rd.next_entry().await {
                let name = e.file_name().to_string_lossy().into_owned();
                if let Some(seq) = name.split('-').next().and_then(|s| s.parse::<u64>().ok()) {
                    if best.as_ref().map(|b| seq > b.0).unwrap_or(true) {
                        best = Some((seq, seq.to_string()));
                    }
                }
            }
        }
        let Some((_, id)) = best else { return Ok(None) };
        let meta = tokio::fs::metadata(self.blob_path(&id)).await?;
        Ok(Some(StoredPart { provider: "local".into(), id, access: Default::default(), size: meta.len(), checksum: None }))
    }

    async fn health(&self) -> Result<HealthStatus> {
        let writable = tokio::fs::metadata(&self.root).await.map(|m| m.is_dir()).unwrap_or(false);
        Ok(HealthStatus { ok: writable, latency_ms: None, detail: self.root.display().to_string() })
    }
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn sanitize_tag(s: &str) -> String {
    sanitize(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stream_roundtrip_and_tags() {
        let dir = tempfile::tempdir().unwrap();
        let p = LocalProvider::new(dir.path()).unwrap();
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 256) as u8).collect();
        let mut r = data.as_slice();
        let (s, _) = p.put_part_stream(&mut r, data.len() as u64, "f.bin", None, None).await.unwrap();
        assert_eq!(p.get_range(&s, 10, 20).await.unwrap(), &data[10..30]);
        p.put_blob(b"index", "index.json", "index").await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        p.put_blob(b"index2", "index.json", "index").await.unwrap();
        let latest = p.find_latest_tagged("index").await.unwrap().unwrap();
        assert_eq!(p.get_blob(&latest).await.unwrap(), b"index2");
    }

    #[tokio::test]
    async fn short_read_leaves_no_blob() {
        let dir = tempfile::tempdir().unwrap();
        let p = LocalProvider::new(dir.path()).unwrap();
        let mut r = &b"abc"[..];
        assert!(p.put_part_stream(&mut r, 100, "x", None, None).await.is_err());
        assert_eq!(std::fs::read_dir(dir.path().join("blobs")).unwrap().count(), 0);
    }
}

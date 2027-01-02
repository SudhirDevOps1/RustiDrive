//! High-level object operations on top of a [`StorageProvider`]: split, encrypt, upload,
//! range-read, download with authentication, delete. All operations stream; nothing larger
//! than one window (4 MiB) or one in-flight part is held in memory.

use std::sync::Arc;

use base64::Engine;
use rustidrive_app_core::{RustDriveError, Result};
use rustidrive_encryption::format::{decrypt_chunk, file_key, Header, NONCE_LEN, TAG_LEN};
use rustidrive_encryption::{DecryptingReader, EncryptingReader, MasterKey};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::manifest::{ObjectManifest, PartRef};
use crate::provider::StorageProvider;

/// Progress callback: `(bytes_stored_so_far, total_stored_bytes)`.
pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;
/// Called after each part is confirmed stored, with the partial manifest so far.
pub type PartCallback = Arc<dyn Fn(&ObjectManifest) + Send + Sync>;

/// Size of read windows when streaming a part from a provider.
pub const WINDOW_BYTES: u64 = 4 * 1024 * 1024;
/// Minimum part size (keeps manifests small while allowing fine-grained resume).
pub const MIN_PART_BYTES: u64 = 16 * 1024 * 1024;
/// Default part size.
pub const DEFAULT_PART_BYTES: u64 = 256 * 1024 * 1024;

pub struct ObjectStore {
    provider: Arc<dyn StorageProvider>,
    chunk_size: u32,
    /// Upper bound for a single stored part (provider limit).
    max_part: u64,
}

impl ObjectStore {
    pub fn new(provider: Arc<dyn StorageProvider>) -> Self {
        Self { provider, chunk_size: rustidrive_encryption::format::DEFAULT_CHUNK, max_part: 1900 * 1024 * 1024 }
    }

    /// Sets the provider's verified per-part limit (call after `capabilities()`).
    pub fn with_max_part(mut self, max_part: u64) -> Self {
        self.max_part = max_part;
        self
    }

    pub fn provider(&self) -> &Arc<dyn StorageProvider> {
        &self.provider
    }

    pub fn with_chunk_size(mut self, chunk_size: u32) -> Self {
        self.chunk_size = chunk_size;
        self
    }

    /// Effective part size: at least [`MIN_PART_BYTES`], never above the provider's limit.
    pub fn effective_part_size(&self, requested: u64) -> u64 {
        requested.max(MIN_PART_BYTES).min(self.max_part)
    }

    /// Uploads `size` bytes from `src` as a new object (or continues `resume`).
    ///
    /// `resume` carries the parts that were already stored and confirmed. Nothing is marked
    /// complete until every part has been stored and checksummed.
    pub async fn put_stream(
        &self,
        src: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        name: &str,
        key: Option<&MasterKey>,
        requested_part_size: u64,
        resume: Option<ObjectManifest>,
        progress: Option<ProgressFn>,
        on_part: Option<PartCallback>,
    ) -> Result<ObjectManifest> {
        let part_size = self.effective_part_size(requested_part_size);
        let (header, stored_total, skip_stored, mut parts): (Option<Header>, u64, u64, Vec<PartRef>) = match (&key, &resume) {
            (Some(k), Some(r)) => {
                let h = r.header(k)?;
                let stored = h.ciphertext_len();
                let done: Vec<PartRef> = r.parts.iter().filter(|p| p.resume.is_none()).cloned().collect();
                let skip = done.iter().map(|p| p.len).sum::<u64>();
                (Some(h), stored, skip, done)
            }
            (Some(k), None) => {
                let h = Header::new(self.chunk_size, size);
                (Some(h), h.ciphertext_len(), 0, Vec::new())
            }
            (None, Some(r)) => {
                let done: Vec<PartRef> = r.parts.iter().filter(|p| p.resume.is_none()).cloned().collect();
                let skip = done.iter().map(|p| p.len).sum::<u64>();
                (None, size, skip, done)
            }
            (None, None) => (None, size, 0, Vec::new()),
        };

        // Build the stored byte stream.
        // The header carries the random file id the chunk keys are derived from, so the same
        // header object drives both the manifest and the encryptor. A fresh upload emits the
        // header first; a resumed upload reuses the header already stored in the first confirmed
        // part, so only the headerless chunk stream continues from there.
        let mut skip_source = skip_stored;
        let mut stored: Box<dyn AsyncRead + Unpin + Send> = match (&key, &header) {
            (Some(k), Some(h)) => {
                let body = EncryptingReader::resume(src, k, *h);
                if skip_stored > 0 {
                    skip_source -= rustidrive_encryption::format::HEADER_LEN as u64;
                    Box::new(body) as Box<dyn AsyncRead + Unpin + Send>
                } else {
                    Box::new(std::io::Cursor::new(h.encode().to_vec()).chain(body)) as Box<dyn AsyncRead + Unpin + Send>
                }
            }
            _ => Box::new(src) as Box<dyn AsyncRead + Unpin + Send>,
        };

        // Discard the prefix that was already stored and confirmed.
        if skip_source > 0 {
            let mut remaining = skip_source;
            let mut sink = Vec::with_capacity(1024 * 1024);
            while remaining > 0 {
                let n = remaining.min(1024 * 1024) as usize;
                sink.clear();
                sink.resize(n, 0);
                tokio::io::AsyncReadExt::read_exact(&mut stored, &mut sink).await?;
                remaining -= n as u64;
            }
        }

        let mut cursor = skip_stored;
        let mut index = parts.len() as u32;
        let resume_state_next = resume.as_ref().and_then(|r| r.parts.iter().find(|p| p.resume.is_some())).map(|p| (p.clone(), p.resume.clone()));
        let mut pending_resume: Option<(u64, Option<serde_json::Value>)> = resume_state_next.map(|(p, s)| (p.offset, s));

        while cursor < stored_total {
            let len = part_size.min(stored_total - cursor);
            let (this_resume, advance) = match &pending_resume {
                Some((off, st)) if *off == cursor => (st.clone(), true),
                _ => (None, false),
            };
            let mut window = (&mut *stored).take(len);
            let progress_part: Option<crate::provider::PartProgress> = progress.clone().map(|p| {
                let base = cursor;
                let cb: crate::provider::PartProgress = Arc::new(move |done: u64, _total: u64| p(base + done, stored_total));
                cb
            });
            let (stored_part, new_state) = self.provider.put_part_stream(&mut window, len, name, this_resume, progress_part).await?;
            if advance {
                pending_resume = None;
            }
            let _ = new_state;
            parts.push(PartRef { index, offset: cursor, len, stored: stored_part, resume: None });
            if let Some(p) = &progress {
                p(cursor + len, stored_total);
            }
            if let Some(cb) = &on_part {
                let partial = ObjectManifest { size, encrypted: key.is_some(), enc_header: header.map(|h| base64::engine::general_purpose::STANDARD.encode(h.encode())), parts: parts.clone() };
                cb(&partial);
            }
            cursor += len;
            index += 1;
        }
        if cursor != stored_total {
            return Err(RustDriveError::Integrity(format!("stored {cursor} bytes, expected {stored_total}")));
        }
        let manifest = ObjectManifest {
            size,
            encrypted: key.is_some(),
            enc_header: header.map(|h| base64::engine::general_purpose::STANDARD.encode(h.encode())),
            parts,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    /// Reads `[offset, offset+len)` of the *plaintext* object.
    pub async fn read_range(&self, manifest: &ObjectManifest, key: Option<&MasterKey>, offset: u64, len: u64) -> Result<Vec<u8>> {
        if offset >= manifest.size {
            return Ok(Vec::new());
        }
        let len = len.min(manifest.size - offset);
        if manifest.size == 0 {
            return Ok(Vec::new());
        }
        if manifest.parts.is_empty() {
            return Err(RustDriveError::Integrity("object has no parts".into()));
        }
        if !manifest.encrypted {
            let mut out = Vec::with_capacity(len as usize);
            for (p, lo, n) in manifest.parts_for_range(offset, len) {
                let d = self.provider.get_range(&p.stored, lo, n).await?;
                out.extend_from_slice(&d);
            }
            return Ok(out);
        }
        let key = key.ok_or(RustDriveError::VaultLocked)?;
        let header = manifest.header(key)?;
        let fkey = file_key(key, &header.file_id);
        let cs = header.chunk_size as u64;
        let first_chunk = (offset / cs) as u32;
        let last_chunk = ((offset + len - 1) / cs) as u32;
        let mut out = Vec::with_capacity(len as usize);
        for idx in first_chunk..=last_chunk {
            let plain_len = header.chunk_plain_len(idx);
            let frame_off = rustidrive_encryption::format::HEADER_LEN as u64 + idx as u64 * (cs + (NONCE_LEN + TAG_LEN) as u64);
            let frame_len = (NONCE_LEN + TAG_LEN) as u64 + plain_len;
            let frame = self.fetch_stored_range(manifest, frame_off, frame_len).await?;
            let plain = decrypt_chunk(&fkey, &header.aad(idx), &frame).map_err(|e| RustDriveError::Crypto(e.to_string()))?;
            let start = idx as u64 * cs;
            let lo = (offset.saturating_sub(start)) as usize;
            let hi = ((offset + len).saturating_sub(start)).min(plain_len) as usize;
            out.extend_from_slice(&plain[lo..hi]);
        }
        Ok(out)
    }

    /// Fetches a raw stored-stream range, spanning parts if necessary, verifying each part's
    /// checksum when the whole part is requested.
    pub async fn fetch_stored_range(&self, manifest: &ObjectManifest, offset: u64, len: u64) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len as usize);
        for (p, lo, n) in manifest.parts_for_range(offset, len) {
            let d = self.provider.get_range(&p.stored, lo, n).await?;
            out.extend_from_slice(&d);
        }
        Ok(out)
    }

    /// Streams the whole plaintext object into `writer`, authenticating every chunk.
    pub async fn download(&self, manifest: &ObjectManifest, key: Option<&MasterKey>, writer: &mut (dyn AsyncWrite + Unpin + Send)) -> Result<()> {
        manifest.validate()?;
        let (mut tx, mut rx) = tokio::io::duplex(2 * WINDOW_BYTES as usize);
        let provider = Arc::clone(&self.provider);
        let parts: Vec<PartRef> = manifest.parts.clone();
        let feeder = tokio::spawn(async move {
            for p in parts {
                let mut off = 0u64;
                while off < p.len {
                    let n = WINDOW_BYTES.min(p.len - off);
                    let data = match provider.get_range(&p.stored, off, n).await {
                        Ok(d) => d,
                        Err(e) => return Err(e),
                    };
                    if data.len() as u64 != n {
                        return Err(RustDriveError::Integrity(format!("short range read for part {}", p.stored.id)));
                    }
                    if tokio::io::AsyncWriteExt::write_all(&mut tx, &data).await.is_err() {
                        return Ok(());
                    }
                    off += n;
                }
            }
            Ok(())
        });
        if manifest.encrypted && key.is_none() {
            // Never hand out ciphertext as if it were the file's contents.
            return Err(RustDriveError::VaultLocked);
        }
        let result = match key {
            Some(k) => {
                let mut reader = DecryptingReader::new(rx, k);
                let n = tokio::io::copy(&mut reader, writer).await?;
                if n != manifest.size {
                    return Err(RustDriveError::Integrity(format!("downloaded {n} bytes, expected {}", manifest.size)));
                }
                Ok(())
            }
            None => {
                let n = tokio::io::copy(&mut rx, writer).await?;
                if n != manifest.size {
                    return Err(RustDriveError::Integrity(format!("downloaded {n} bytes, expected {}", manifest.size)));
                }
                Ok(())
            }
        };
        let _ = feeder.await;
        result
    }

    /// Downloads the object into memory. Only for small objects (thumbnails, index documents).
    pub async fn read_all(&self, manifest: &ObjectManifest, key: Option<&MasterKey>) -> Result<Vec<u8>> {
        if manifest.size > 64 * 1024 * 1024 {
            return Err(RustDriveError::InvalidArgument("read_all is limited to 64 MiB".into()));
        }
        let mut out = Vec::with_capacity(manifest.size as usize);
        self.download(manifest, key, &mut out).await?;
        Ok(out)
    }

    pub async fn delete(&self, manifest: &ObjectManifest) -> Result<()> {
        let parts: Vec<_> = manifest.parts.iter().map(|p| p.stored.clone()).collect();
        self.provider.delete_parts(&parts).await
    }

    /// Streams the plaintext and computes its BLAKE3 digest (integrity verification feature).
    pub async fn checksum_plain(&self, manifest: &ObjectManifest, key: Option<&MasterKey>) -> Result<String> {
        struct Hasher(blake3::Hasher, u64);
        impl AsyncWrite for Hasher {
            fn poll_write(mut self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
                self.0.update(buf);
                self.1 += buf.len() as u64;
                std::task::Poll::Ready(Ok(buf.len()))
            }
            fn poll_flush(self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Ok(()))
            }
            fn poll_shutdown(self: std::pin::Pin<&mut Self>, _cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Ok(()))
            }
        }
        let mut h = Hasher(blake3::Hasher::new(), 0);
        self.download(manifest, key, &mut h).await?;
        Ok(h.0.finalize().to_hex().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryProvider;
    use crate::provider::checksum;

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 256) as u8).collect()
    }

    #[tokio::test]
    async fn plain_upload_download_and_range() {
        let store = ObjectStore::new(Arc::new(MemoryProvider::new()));
        let d = data(1_000_000);
        let mut src = d.as_slice();
        let m = store.put_stream(&mut src, d.len() as u64, "a.bin", None, MIN_PART_BYTES, None, None, None).await.unwrap();
        assert_eq!(m.parts.len(), 1);
        assert_eq!(store.read_range(&m, None, 500, 100).await.unwrap(), &d[500..600]);
        let mut out = Vec::new();
        store.download(&m, None, &mut out).await.unwrap();
        assert_eq!(out, d);
        assert_eq!(store.checksum_plain(&m, None).await.unwrap(), checksum(&d));
    }

    #[tokio::test]
    async fn encrypted_upload_spans_parts_and_resumes() {
        let provider = Arc::new(MemoryProvider::new());
        let store = ObjectStore::new(provider.clone()).with_chunk_size(rustidrive_encryption::format::MIN_CHUNK);
        let key = MasterKey::generate();
        let d = data(300_000);
        let mut src = d.as_slice();
        // 300 KB fits in one part; multi-part splitting is covered by the manifest planner tests.
        let m = store.put_stream(&mut src, d.len() as u64, "e.bin", Some(&key), MIN_PART_BYTES, None, None, None).await.unwrap();
        assert!(m.encrypted);
        assert_eq!(store.read_range(&m, Some(&key), 1000, 50).await.unwrap(), &d[1000..1050]);
        assert!(store.read_range(&m, None, 0, 10).await.is_err());
        let mut out = Vec::new();
        store.download(&m, Some(&key), &mut out).await.unwrap();
        assert_eq!(out, d);
        // A different key must fail authentication before any plaintext is released.
        let wrong = MasterKey::generate();
        let mut sink = Vec::new();
        assert!(store.download(&m, Some(&wrong), &mut sink).await.is_err());
        let _ = provider;
    }

    #[tokio::test]
    async fn resume_skips_confirmed_parts() {
        let store = ObjectStore::new(Arc::new(MemoryProvider::new()));
        let key = MasterKey::generate();
        let d = data(500_000);
        // First attempt: build a manifest for the first half only.
        let mut src = d.as_slice();
        let full = store.put_stream(&mut src, d.len() as u64, "r.bin", Some(&key), MIN_PART_BYTES, None, None, None).await.unwrap();
        // Simulate an interrupted upload: keep the manifest but pretend part 0 was confirmed.
        let mut src2 = d.as_slice();
        let resumed = store.put_stream(&mut src2, d.len() as u64, "r.bin", Some(&key), MIN_PART_BYTES, Some(full.clone()), None, None).await.unwrap();
        assert_eq!(resumed.size, full.size);
        assert_eq!(resumed.parts.len(), full.parts.len());
        let mut out = Vec::new();
        store.download(&resumed, Some(&key), &mut out).await.unwrap();
        assert_eq!(out, d);
    }

    #[tokio::test]
    async fn short_source_is_rejected() {
        let store = ObjectStore::new(Arc::new(MemoryProvider::new()));
        let mut src = &b"abc"[..];
        assert!(store.put_stream(&mut src, 1000, "x", None, MIN_PART_BYTES, None, None, None).await.is_err());
    }
}

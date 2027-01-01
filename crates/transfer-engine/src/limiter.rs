//! Token-bucket bandwidth limiting applied at the storage-provider boundary.
//!
//! Downloads are throttled by debiting bytes returned from `get_range`. Uploads are throttled
//! by pumping the source through a bounded duplex channel, waiting for tokens between chunks,
//! so the provider never reads faster than the cap.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rustidrive_app_core::Result;
use tokio::io::{AsyncRead, ReadBuf};

use rustidrive_storage_engine::provider::{Capabilities, HealthStatus, PartProgress, StorageProvider, StoredPart};

/// Shared limiter. A limit of `0` means unlimited.
pub struct RateLimiter {
    limit_bps: AtomicU64,
    state: Mutex<Bucket>,
}

struct Bucket {
    tokens: f64,
    updated: Instant,
}

impl RateLimiter {
    pub fn new(limit_bps: Option<u64>) -> Arc<Self> {
        Arc::new(Self { limit_bps: AtomicU64::new(limit_bps.unwrap_or(0)), state: Mutex::new(Bucket { tokens: f64::MAX, updated: Instant::now() }) })
    }

    pub fn limit(&self) -> Option<u64> {
        match self.limit_bps.load(Ordering::Relaxed) {
            0 => None,
            n => Some(n),
        }
    }

    pub fn set_limit(&self, bps: Option<u64>) {
        self.limit_bps.store(bps.unwrap_or(0), Ordering::Relaxed);
        let mut st = self.state.lock().expect("limiter mutex");
        st.tokens = 0.0;
        st.updated = Instant::now();
    }

    /// Non-blocking reservation: `Ok` when tokens are available now, otherwise the suggested wait.
    pub fn try_reserve(&self, bytes: u64) -> std::result::Result<(), Duration> {
        let limit = self.limit_bps.load(Ordering::Relaxed);
        if limit == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let mut st = self.state.lock().expect("limiter mutex");
        let elapsed = now.duration_since(st.updated).as_secs_f64();
        st.tokens = (st.tokens + elapsed * limit as f64).min(limit as f64);
        st.updated = now;
        if st.tokens >= bytes as f64 {
            st.tokens -= bytes as f64;
            return Ok(());
        }
        let deficit = bytes as f64 - st.tokens;
        Err(Duration::from_secs_f64((deficit / limit as f64).clamp(0.001, 1.0)))
    }

    /// Waits until `bytes` may be transferred.
    pub async fn wait(&self, bytes: u64) {
        let limit = self.limit_bps.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return;
        }
        loop {
            let now = Instant::now();
            let wait = {
                let mut st = self.state.lock().expect("limiter mutex");
                let elapsed = now.duration_since(st.updated).as_secs_f64();
                st.tokens = (st.tokens + elapsed * limit as f64).min(limit as f64);
                st.updated = now;
                if st.tokens >= bytes as f64 {
                    st.tokens -= bytes as f64;
                    return;
                }
                let deficit = bytes as f64 - st.tokens;
                Duration::from_secs_f64((deficit / limit as f64).clamp(0.001, 0.25))
            };
            tokio::time::sleep(wait).await;
        }
    }
}

/// Largest read granted at once, so a single `poll_read` never bypasses the bucket.
const MAX_GRANT: usize = 64 * 1024;

/// Pull-based throttled reader used for uploads.
pub struct ThrottledSource<R: AsyncRead + Unpin> {
    inner: R,
    limiter: Arc<RateLimiter>,
    timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    /// Scratch window: the inner reader never fills more than one grant per poll.
    scratch: Box<[u8]>,
}

impl<R: AsyncRead + Unpin> ThrottledSource<R> {
    pub fn new(inner: R, limiter: Arc<RateLimiter>) -> Self {
        Self { inner, limiter, timer: None, scratch: vec![0u8; MAX_GRANT].into_boxed_slice() }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for ThrottledSource<R> {
    fn poll_read(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Some(t) = &mut this.timer {
            if t.as_mut().poll(cx).is_pending() {
                return std::task::Poll::Pending;
            }
            this.timer = None;
        }
        if this.limiter.limit().is_some() {
            if let Err(wait) = this.limiter.try_reserve(MAX_GRANT as u64) {
                this.timer = Some(Box::pin(tokio::time::sleep(wait)));
                return std::task::Poll::Pending;
            }
        }
        // Read at most one grant into the scratch window, then copy it to the caller's
        // buffer. Reservations are refunded for bytes the inner reader did not deliver.
        let n = this.scratch.len().min(buf.remaining());
        let mut window = ReadBuf::new(&mut this.scratch[..n]);
        let r = std::pin::Pin::new(&mut this.inner).poll_read(cx, &mut window);
        let got = window.filled().len();
        match &r {
            std::task::Poll::Ready(Ok(())) => buf.put_slice(window.filled()),
            _ => {}
        }
        if this.limiter.limit().is_some() && got < n {
            let mut st = this.limiter.state.lock().expect("limiter mutex");
            st.tokens = (st.tokens + (n - got) as f64).min(this.limiter.limit().unwrap_or(0) as f64);
        }
        r
    }
}

/// Provider decorator that applies the limiter to every transfer.
pub struct ThrottledProvider {
    inner: Arc<dyn StorageProvider>,
    up: Arc<RateLimiter>,
    down: Arc<RateLimiter>,
}

impl ThrottledProvider {
    pub fn new(inner: Arc<dyn StorageProvider>, up: Arc<RateLimiter>, down: Arc<RateLimiter>) -> Self {
        Self { inner, up, down }
    }
}

#[async_trait]
impl StorageProvider for ThrottledProvider {
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    async fn capabilities(&self) -> Result<Capabilities> {
        self.inner.capabilities().await
    }
    async fn put_blob(&self, data: &[u8], name: &str, tag: &str) -> Result<StoredPart> {
        self.up.wait(data.len() as u64).await;
        self.inner.put_blob(data, name, tag).await
    }
    async fn get_blob(&self, part: &StoredPart) -> Result<Vec<u8>> {
        let d = self.inner.get_blob(part).await?;
        self.down.wait(d.len() as u64).await;
        Ok(d)
    }
    async fn put_part_stream(
        &self,
        data: &mut (dyn AsyncRead + Unpin + Send),
        size: u64,
        name: &str,
        resume_state: Option<serde_json::Value>,
        progress: Option<PartProgress>,
    ) -> Result<(StoredPart, Option<serde_json::Value>)> {
        let mut throttled = ThrottledSource::new(data, Arc::clone(&self.up));
        self.inner.put_part_stream(&mut throttled, size, name, resume_state, progress).await
    }
    async fn get_range(&self, part: &StoredPart, offset: u64, len: u64) -> Result<Vec<u8>> {
        let d = self.inner.get_range(part, offset, len).await?;
        self.down.wait(d.len() as u64).await;
        Ok(d)
    }
    async fn delete_parts(&self, parts: &[StoredPart]) -> Result<()> {
        self.inner.delete_parts(parts).await
    }
    async fn find_latest_tagged(&self, tag: &str) -> Result<Option<StoredPart>> {
        self.inner.find_latest_tagged(tag).await
    }
    async fn health(&self) -> Result<HealthStatus> {
        self.inner.health().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_storage_engine::memory::MemoryProvider;

    #[tokio::test(start_paused = true)]
    async fn limiter_delays_when_capped() {
        let l = RateLimiter::new(Some(1000));
        l.state.lock().unwrap().tokens = 0.0;
        let t0 = tokio::time::Instant::now();
        l.wait(1000).await;
        assert!(t0.elapsed() >= Duration::from_millis(900));
    }

    #[tokio::test]
    async fn unlimited_passes_immediately() {
        let l = RateLimiter::new(None);
        l.wait(10_000_000).await;
    }

    #[tokio::test]
    async fn throttled_provider_roundtrips() {
        let inner = Arc::new(MemoryProvider::new());
        let p = ThrottledProvider::new(inner, RateLimiter::new(None), RateLimiter::new(None));
        let data: Vec<u8> = (0..600_000u32).map(|i| (i % 256) as u8).collect();
        let mut src = data.as_slice();
        let (s, _) = p.put_part_stream(&mut src, data.len() as u64, "x", None, None).await.unwrap();
        assert_eq!(p.get_range(&s, 0, data.len() as u64).await.unwrap(), data);
    }

    #[tokio::test]
    async fn throttled_provider_reports_short_source() {
        let inner = Arc::new(MemoryProvider::new());
        let p = ThrottledProvider::new(inner, RateLimiter::new(None), RateLimiter::new(None));
        let mut src = &b"abc"[..];
        assert!(p.put_part_stream(&mut src, 100, "x", None, None).await.is_err());
    }
}

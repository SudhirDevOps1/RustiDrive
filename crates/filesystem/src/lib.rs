//! # rustidrive-filesystem
//!
//! Exposes the cloud index as a real operating-system drive.
//!
//! * [`backend::DriveBackend`] — platform-agnostic operations (list, read, write-through,
//!   rename, delete) on top of the metadata store, cache, transfer engine and object store.
//! * [`VirtualFilesystem`] — the small async trait every platform adapter implements.
//! * `fuse` — Linux (FUSE3 via fusermount) and macOS (macFUSE) adapter.
//! * `winfs` — Windows adapter using WinFSP.
//!
//! Filesystem callbacks never block on the network: each callback dispatches onto the Tokio
//! runtime through a bounded queue and replies asynchronously; the mount is only reported as
//! mounted after the OS confirms it.

pub mod backend;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod fuse;
#[cfg(windows)]
pub mod winfs;

use std::sync::Arc;

use async_trait::async_trait;
use rustidrive_app_core::Result;

/// Platform-neutral entry description.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryInfo {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime_ms: i64,
}

/// Status of the virtual drive.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountStatus {
    pub mounted: bool,
    pub mount_point: String,
    pub backend: String,
    pub error: Option<String>,
}

/// The operations a mounted drive must support. Paths are absolute and slash-separated.
#[async_trait]
pub trait VirtualFilesystem: Send + Sync {
    async fn entry(&self, path: &str) -> Result<EntryInfo>;
    async fn list_dir(&self, path: &str) -> Result<Vec<EntryInfo>>;
    async fn read_at(&self, path: &str, offset: u64, len: u64) -> Result<Vec<u8>>;
    async fn mkdir(&self, path: &str) -> Result<()>;
    async fn create_file(&self, path: &str) -> Result<()>;
    /// Appends/overwrites at `offset` in the staging copy of `path`.
    async fn write_at(&self, path: &str, offset: u64, data: &[u8]) -> Result<u32>;
    /// Called when a handle with writes is closed; starts the upload and returns immediately.
    async fn release(&self, path: &str, written: bool) -> Result<()>;
    async fn rename(&self, from: &str, to: &str) -> Result<()>;
    async fn remove(&self, path: &str) -> Result<()>;
    async fn set_mtime(&self, path: &str, mtime_ms: i64) -> Result<()>;
}

/// A mounted filesystem handle. Dropping it unmounts.
pub struct MountedFs {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fuse: Option<fuser::BackgroundSession>,
    #[cfg(windows)]
    pub win: Option<std::sync::Mutex<crate::winfs::WinMount>>,
    pub status: MountStatus,
}

impl MountedFs {
    pub fn unmount(mut self) -> Result<()> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(s) = self.fuse.take() {
            let _ = s.join();
        }
        #[cfg(windows)]
        if let Some(m) = self.win.take() {
            if let Ok(mut g) = m.lock() {
                g.unmount();
            }
        }
        Ok(())
    }
}

/// Shared async drive used by all platform adapters.
pub type SharedBackend = Arc<backend::DriveBackend>;

//! Mount helpers shared by commands and startup.

use rustidrive_app_core::{config::AppSettings, Result};
use rustidrive_filesystem::{MountedFs, SharedBackend};

/// Mounts the backend according to the platform and settings. Returns only after the OS
/// confirms the mount; otherwise the error is surfaced (never a fake mount).
pub async fn mount_backend(backend: SharedBackend, settings: &AppSettings) -> Result<MountedFs> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let point = expand_mount_point(&settings.mount_point);
        tokio::task::spawn_blocking(move || rustidrive_filesystem::fuse::mount(backend, std::path::Path::new(&point))).await.map_err(|e| rustidrive_app_core::RustDriveError::Mount(e.to_string()))?
    }
    #[cfg(windows)]
    {
        let letter = settings.drive_letter.clone();
        rustidrive_filesystem::winfs::mount(backend, &letter)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (backend, settings);
        Err(rustidrive_app_core::RustDriveError::Unsupported("virtual drives are not supported on this platform".into()))
    }
}

fn expand_mount_point(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest).to_string_lossy().into_owned();
        }
    }
    p.to_string()
}

//! Reveal a path in the platform file manager or open it with the default application.

use std::path::Path;
use rustidrive_app_core::{Result, RustDriveError};

/// Opens `path` with the operating system's default handler.
pub fn open_path(path: &Path) -> Result<()> {
    let p = path.to_path_buf();
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(&p).spawn().map(|_| ()).map_err(|e| RustDriveError::Io(e.to_string()))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&p).spawn().map(|_| ()).map_err(|e| RustDriveError::Io(e.to_string()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&p).spawn().map(|_| ()).map_err(|e| RustDriveError::Io(e.to_string()))
    }
}

/// Reveals the parent folder of `path` in the file manager.
pub fn reveal_in_folder(path: &Path) -> Result<()> {
    let dir = path.parent().filter(|p| p.exists()).unwrap_or(path);
    open_path(dir)
}

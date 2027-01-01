//! Well-known application directories and crash-safe file helpers.
//!
//! Layout (per user, no administrator rights required):
//!
//! | Purpose | Windows | Linux | macOS |
//! |---|---|---|---|
//! | config | `%APPDATA%\RustiDrive` | `$XDG_CONFIG_HOME/rustidrive` | `~/Library/Application Support/RustiDrive` |
//! | cache | `%LOCALAPPDATA%\RustiDrive\cache` | `$XDG_CACHE_HOME/rustidrive` | `~/Library/Caches/RustiDrive` |
//! | data (database, sessions) | `%APPDATA%\RustiDrive` | `$XDG_DATA_HOME/rustidrive` | `~/Library/Application Support/RustiDrive` |
//! | logs | config dir `logs\` | cache dir `logs/` | cache dir `logs/` |
//!
//! An override (`RUSTIDRIVE_HOME`) exists for portable builds and tests.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::{Result, RustDriveError};

/// Resolves all application directories.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
    /// Portable-mode flag: when true everything lives under one user-chosen folder.
    pub portable: bool,
}

impl AppPaths {
    /// Resolves directories, honouring `RUSTIDRIVE_HOME` (portable builds and tests).
    pub fn resolve() -> Result<Self> {
        if let Some(home) = std::env::var_os("RUSTIDRIVE_HOME") {
            let home = PathBuf::from(home);
            let p = Self {
                config_dir: home.join("config"),
                data_dir: home.join("data"),
                cache_dir: home.join("cache"),
                log_dir: home.join("logs"),
                portable: true,
            };
            p.ensure_all()?;
            return Ok(p);
        }
        let config_dir = dirs::config_dir()
            .ok_or_else(|| RustDriveError::Other("cannot locate the user configuration directory".into()))?
            .join("RustiDrive");
        let data_dir = dirs::data_dir()
            .or_else(dirs::config_dir)
            .ok_or_else(|| RustDriveError::Other("cannot locate the user data directory".into()))?
            .join("RustiDrive");
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| std::env::temp_dir())
            .join("RustiDrive")
            .join("cache");
        let log_dir = cache_dir.parent().unwrap_or(&cache_dir).join("logs");
        let p = Self { config_dir, data_dir, cache_dir, log_dir, portable: false };
        p.ensure_all()?;
        Ok(p)
    }

    fn ensure_all(&self) -> Result<()> {
        for d in [&self.config_dir, &self.data_dir, &self.cache_dir, &self.log_dir] {
            fs::create_dir_all(d)?;
            restrict_permissions(d);
        }
        Ok(())
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }
    pub fn database_file(&self) -> PathBuf {
        self.data_dir.join("metadata.db")
    }
    pub fn session_file(&self) -> PathBuf {
        self.data_dir.join("telegram-session.sqlite")
    }
    pub fn vault_file(&self) -> PathBuf {
        self.data_dir.join("vault.json")
    }
    pub fn cache_key_file(&self) -> PathBuf {
        self.data_dir.join("cache.key")
    }
    pub fn device_id_file(&self) -> PathBuf {
        self.data_dir.join("device.id")
    }
    pub fn staging_dir(&self) -> PathBuf {
        self.cache_dir.join("staging")
    }
}

/// On Unix, keep the directories private to the user (best effort; never fatal).
fn restrict_permissions(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

/// Writes `bytes` to `path` atomically: write to a sibling temp file, fsync, then rename over
/// the destination. A crash can leave a `.tmp-` file behind but never a half-written target.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or_else(|| RustDriveError::InvalidArgument("path has no parent".into()))?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| RustDriveError::Io(format!("persist failed: {}", e.error)))?;
    restrict_permissions(path);
    Ok(())
}

/// Reads a file, returning `None` when it does not exist.
pub fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Removes a file if it exists; ignores "not found".
pub fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Formats a byte count for humans (base 2).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cfg").join("x.json");
        atomic_write(&p, b"one").unwrap();
        atomic_write(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
    }

    #[test]
    fn human_size_is_stable() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(10 * 1024 * 1024), "10.0 MB");
    }
}

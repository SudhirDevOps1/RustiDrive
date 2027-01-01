//! Stable per-installation device identity used by the sync engine.

use std::fs;
use std::path::Path;

use crate::error::Result;
use uuid::Uuid;

/// Identifies this installation. The id is random, stored locally and never derived from
/// hardware, so it cannot be used to fingerprint the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

pub fn os_name() -> String {
    let os = if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "Unknown"
    };
    let arch = if cfg!(target_arch = "x86_64") { "x64" } else if cfg!(target_arch = "aarch64") { "arm64" } else { "unknown" };
    format!("{os} ({arch})")
}

/// Loads or creates the device identity file.
pub fn load_or_create(path: &Path) -> Result<Device> {
    if let Ok(s) = fs::read_to_string(path) {
        let id = s.trim().to_string();
        if Uuid::parse_str(&id).is_ok() {
            let name = hostname();
            return Ok(Device { id, name });
        }
    }
    let id = Uuid::new_v4().to_string();
    crate::paths::atomic_write(path, id.as_bytes())?;
    Ok(Device { id, name: hostname() })
}

fn hostname() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "RustiDrive Device".to_string());
    let host = host.trim().to_string();
    if host.is_empty() {
        format!("RustiDrive on {}", os_name())
    } else {
        format!("{host} · {}", os_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_is_stable_across_loads() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("device.id");
        let a = load_or_create(&p).unwrap();
        let b = load_or_create(&p).unwrap();
        assert_eq!(a.id, b.id);
        assert!(Uuid::parse_str(&a.id).is_ok());
    }

    #[test]
    fn corrupt_device_file_is_regenerated() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("device.id");
        fs::write(&p, "garbage").unwrap();
        let d = load_or_create(&p).unwrap();
        assert!(Uuid::parse_str(&d.id).is_ok());
    }
}

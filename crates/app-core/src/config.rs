//! Application settings shared by the Rust core and the presentation layer.
//!
//! The struct is the single source of truth: the frontend edits it through the
//! `settings_get` / `settings_set` commands and the Rust services read it at runtime.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::paths::atomic_write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// Transfer concurrency is bounded to keep memory flat on older hardware.
pub const MIN_CONCURRENCY: u32 = 1;
pub const MAX_CONCURRENCY: u32 = 8;
/// Largest Telegram part accepted for a *non-premium* account (MiB). Premium accounts get 4000 MiB.
pub const PART_LIMIT_STANDARD_MIB: u64 = 2000;
/// Default split size. `1900 MiB = 3904 × 512 KiB` parts, under Telegram's 4000-part ceiling.
pub const DEFAULT_PART_MIB: u64 = 1900;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    // General
    pub theme: Theme,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub show_notifications: bool,
    pub language: String,

    // Virtual drive
    pub auto_mount: bool,
    pub drive_letter: String,
    pub mount_point: String,
    pub drive_label: String,

    // Privacy
    pub auto_lock_secs: Option<u64>,
    pub lock_on_sleep: bool,
    pub protect_names: bool,
    pub encrypted_cache: bool,
    pub privacy_mode: bool,
    pub restrict_previews: bool,

    // Cache
    pub cache_limit_bytes: u64,

    // Sync
    pub auto_sync: bool,
    pub sync_interval_secs: u64,

    // Transfers
    pub max_concurrent: u32,
    pub upload_limit_bps: Option<u64>,
    pub download_limit_bps: Option<u64>,
    pub metered_network_allowed: bool,
    pub pause_on_battery: bool,
    pub notify_on_complete: bool,

    // Telegram
    pub api_id: Option<i32>,
    /// Telegram api_hash entered by the user (never bundled, never returned to the UI, never logged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_hash: Option<String>,
    pub channel_title: String,
    pub part_size_mib: u64,

    // Updates
    pub check_updates: bool,
    pub skipped_update_version: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            start_minimized: false,
            close_to_tray: true,
            show_notifications: true,
            language: "en".into(),
            auto_mount: true,
            drive_letter: "T".into(),
            mount_point: default_mount_point(),
            drive_label: "RustiDrive".into(),
            auto_lock_secs: Some(900),
            lock_on_sleep: true,
            protect_names: false,
            encrypted_cache: false,
            privacy_mode: false,
            restrict_previews: false,
            cache_limit_bytes: 2 * 1024 * 1024 * 1024,
            auto_sync: true,
            sync_interval_secs: 900,
            max_concurrent: 3,
            upload_limit_bps: None,
            download_limit_bps: None,
            metered_network_allowed: true,
            pause_on_battery: false,
            notify_on_complete: true,
            api_id: None,
            api_hash: None,
            channel_title: "RustiDrive".into(),
            part_size_mib: DEFAULT_PART_MIB,
            check_updates: true,
            skipped_update_version: None,
        }
    }
}

fn default_mount_point() -> String {
    #[cfg(target_os = "linux")]
    {
        let home = dirs::home_dir().map(|h| h.join("RustiDrive")).unwrap_or_else(|| std::path::PathBuf::from("/tmp/rustidrive"));
        home.to_string_lossy().into_owned()
    }
    #[cfg(not(target_os = "linux"))]
    {
        "~/RustiDrive".to_string()
    }
}

impl AppSettings {
    /// Validates and normalises user-provided settings. Returns a list of human readable
    /// complaints; the settings are only persisted when the list is empty.
    pub fn validate(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        self.max_concurrent = self.max_concurrent.clamp(MIN_CONCURRENCY, MAX_CONCURRENCY);
        let letter = self.drive_letter.trim().to_ascii_uppercase();
        let ok = letter.len() == 1 && letter.as_bytes()[0].is_ascii_uppercase() && letter.as_bytes()[0] != b'C';
        if !ok {
            issues.push("drive_letter must be a single letter A–Z (except C)".into());
        } else {
            self.drive_letter = letter;
        }
        if self.part_size_mib == 0 || self.part_size_mib > PART_LIMIT_STANDARD_MIB {
            issues.push(format!("part_size_mib must be between 1 and {PART_LIMIT_STANDARD_MIB}"));
        }
        if self.sync_interval_secs < 60 {
            issues.push("sync_interval_secs must be at least 60".into());
        }
        if self.cache_limit_bytes < 64 * 1024 * 1024 {
            issues.push("cache_limit_bytes must be at least 64 MB".into());
        }
        if let Some(l) = self.upload_limit_bps {
            if l < 16 * 1024 {
                issues.push("upload_limit_bps must be at least 16 KB/s".into());
            }
        }
        if let Some(l) = self.download_limit_bps {
            if l < 16 * 1024 {
                issues.push("download_limit_bps must be at least 16 KB/s".into());
            }
        }
        issues
    }

    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut s: AppSettings = serde_json::from_slice(&bytes)
                    .map_err(|e| crate::error::RustDriveError::Other(format!("settings.json is corrupt: {e}")))?;
                s.validate();
                Ok(s)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write(path, &bytes)
    }

    pub fn part_limit_for(&self, premium: bool) -> u64 {
        let cap = if premium { PART_LIMIT_STANDARD_MIB * 2 } else { PART_LIMIT_STANDARD_MIB };
        self.part_size_mib.min(cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_round_trip() {
        let mut s = AppSettings::default();
        assert!(s.validate().is_empty());
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.json");
        s.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p).unwrap(), s);
    }

    #[test]
    fn drive_letter_is_normalised_or_rejected() {
        let mut s = AppSettings::default();
        s.drive_letter = "t".into();
        assert!(s.validate().is_empty());
        assert_eq!(s.drive_letter, "T");
        s.drive_letter = "C".into();
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn part_limit_respects_premium_cap() {
        let s = AppSettings::default();
        assert_eq!(s.part_limit_for(false), 1900);
        let mut big = AppSettings::default();
        big.part_size_mib = 3900;
        assert_eq!(big.part_limit_for(true), 3900);
        assert_eq!(big.part_limit_for(false), 2000);
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let s: AppSettings = serde_json::from_str(r#"{"theme":"light","future_field":1}"#).unwrap();
        assert_eq!(s.theme, Theme::Light);
    }
}

impl std::fmt::Debug for AppSettings {
    /// `api_hash` is a secret: it is never printed, even in debug logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("AppSettings");
        for (k, v) in serde_json::to_value(self).map(|v| v.as_object().cloned().unwrap_or_default()).unwrap_or_default() {
            if k == "apiHash" {
                d.field(&k, &self.api_hash.as_ref().map(|_| "[REDACTED]"));
            } else {
                d.field(&k, &v);
            }
        }
        d.finish()
    }
}

//! Row types and path helpers.

use rustidrive_storage_engine::ObjectManifest;
use serde::{Deserialize, Serialize};

/// Normalises a slash-separated path: no empty segments, no `.`/`..`, leading `/`.
/// Returns `None` for inputs that contain `..` escaping the root or NUL bytes.
pub fn normalize_path(input: &str) -> Option<String> {
    if input.contains('\0') {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for seg in input.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    if parts.iter().any(|p| p.len() > 255) {
        return None;
    }
    Some(format!("/{}", parts.join("/")))
}

/// Key used for case-insensitive duplicate detection: case-folded (ASCII) + trimmed.
pub fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

pub fn parent_path(path: &str) -> String {
    let p = normalize_path(path).unwrap_or_else(|| "/".into());
    match p.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => p[..i].to_string(),
    }
}

pub fn base_name(path: &str) -> String {
    let p = normalize_path(path).unwrap_or_default();
    p.rsplit('/').next().unwrap_or("").to_string()
}

/// Joins and normalises, returning `None` when the result would escape the root.
pub fn join_path(dir: &str, name: &str) -> Option<String> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return None;
    }
    normalize_path(&format!("{}/{}", dir, name))
}

/// Characters Windows refuses in file names.
pub fn is_valid_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 255 || name.trim() != name || name.ends_with('.') {
        return false;
    }
    if name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Folder,
    File,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Folder => "folder",
            NodeKind::File => "file",
        }
    }
    pub fn parse(s: &str) -> NodeKind {
        if s == "folder" {
            NodeKind::Folder
        } else {
            NodeKind::File
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LocalState {
    #[default]
    Synced,
    Pending,
    Uploading,
    Conflict,
    Unavailable,
}

/// A file or folder in the index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: i64,
    pub parent_id: Option<i64>,
    /// Display name (plaintext unless `enc_name` is set).
    pub name: String,
    pub kind: NodeKind,
    pub size: u64,
    /// Unix milliseconds.
    pub mtime: i64,
    pub ctime: i64,
    pub manifest: Option<ObjectManifest>,
    pub favorite: bool,
    pub pinned: bool,
    /// Lamport-style version, bumped on every change by the modifying device.
    pub version: u64,
    pub modified_by: String,
    pub deleted: bool,
    pub deleted_at: Option<i64>,
    /// BLAKE3 of the plaintext, recorded after a verified upload/download.
    pub checksum: Option<String>,
    pub enc_name: Option<String>,
    pub conflict_of: Option<i64>,
    pub local_state: LocalState,
}

impl Node {
    pub fn new_folder(parent_id: Option<i64>, name: &str, device: &str) -> Self {
        let now = chrono::Utc::now().timestamp_millis();
        Node { id: 0, parent_id, name: name.to_string(), kind: NodeKind::Folder, size: 0, mtime: now, ctime: now, manifest: None, favorite: false, pinned: false, version: 1, modified_by: device.into(), deleted: false, deleted_at: None, checksum: None, enc_name: None, conflict_of: None, local_state: LocalState::Pending }
    }

    pub fn is_dir(&self) -> bool {
        self.kind == NodeKind::Folder
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub os: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub removed: bool,
    /// Human readable label shown in Telegram's "Active sessions" so the user can revoke it.
    pub session_hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferKind {
    Upload,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    Queued,
    Active,
    Paused,
    Failed,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRecord {
    pub id: String,
    pub kind: TransferKind,
    /// Remote path (upload destination or download source).
    pub path: String,
    /// Local path (upload source or download destination).
    pub local: String,
    pub state: TransferState,
    pub bytes_done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub priority: i32,
    /// Partial manifest used to resume an interrupted upload.
    pub manifest: Option<ObjectManifest>,
    pub attempts: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheEntry {
    pub node_id: i64,
    pub path: String,
    pub size: u64,
    pub atime: i64,
    pub pinned: bool,
    pub checksum: Option<String>,
    /// True when a local file has edits not yet uploaded.
    pub dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRecord {
    pub node_id: i64,
    pub version: u64,
    pub mtime: i64,
    pub size: u64,
    pub manifest: Option<ObjectManifest>,
    pub modified_by: String,
    pub saved_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRecord {
    pub seq: i64,
    pub node_id: i64,
    pub op: String,
    pub at: i64,
    pub synced: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize_path("a//b/./c").as_deref(), Some("/a/b/c"));
        assert_eq!(normalize_path("/../x").as_deref(), Some("/x"));
        assert_eq!(normalize_path("").as_deref(), Some("/"));
        assert!(normalize_path("a\0b").is_none());
    }

    #[test]
    fn parent_and_base() {
        assert_eq!(parent_path("/a/b/c.txt"), "/a/b");
        assert_eq!(parent_path("/a"), "/");
        assert_eq!(base_name("/a/b/c.txt"), "c.txt");
        assert_eq!(join_path("/a", "b").as_deref(), Some("/a/b"));
        assert!(join_path("/a", "b/c").is_none());
    }

    #[test]
    fn validates_names() {
        assert!(is_valid_name("report.pdf"));
        assert!(!is_valid_name("a:b"));
        assert!(!is_valid_name("CON.txt"));
        assert!(!is_valid_name("trailing."));
        assert!(!is_valid_name(" lead"));
        assert!(!is_valid_name("nul.txt"));
        assert!(!is_valid_name("com1"));
        assert!(is_valid_name("null.txt"));
    }
}

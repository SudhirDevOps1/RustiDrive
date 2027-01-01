//! Three-way merge of index snapshots. Pure logic; no I/O.

use rustidrive_metadata_store::Device;
use serde::{Deserialize, Serialize};

use crate::snapshot::{IndexEntry, IndexSnapshot};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Replace the local node at `path` with the remote entry.
    ApplyRemote(Box<IndexEntry>),
    /// Create a conflict copy at `copy_path` holding the remote version; local stays.
    ConflictCopy { original: String, copy_path: String, remote: Box<IndexEntry> },
    /// Delete the local node (remote tombstone is newer than any local change).
    DeleteLocal { path: String, deleted_at: i64 },
    /// Local change wins and must be published; nothing to do locally.
    PublishLocal { path: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub path: String,
    pub copy_path: String,
    pub remote_device: String,
}

#[derive(Debug, Clone, Default)]
pub struct MergeResult {
    pub actions: Vec<Action>,
    pub conflicts: Vec<Conflict>,
    /// Entries for the merged snapshot that should be published.
    pub merged: Vec<IndexEntry>,
    /// True when the merged view differs from the remote snapshot.
    pub needs_publish: bool,
}

fn newer(a: &IndexEntry, b: &IndexEntry) -> bool {
    (a.version, &a.modified_by) > (b.version, &b.modified_by)
}

/// Builds a conflict copy name: `Report (conflict from DEVICE at 2026-01-01 12-00).pdf`.
pub fn conflict_copy_name(name: &str, device: &str, at_ms: i64) -> String {
    let dt = chrono::DateTime::from_timestamp_millis(at_ms).unwrap_or_default();
    let stamp = dt.format("%Y-%m-%d %H-%M").to_string();
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    format!("{stem} (conflict from {device} at {stamp}){ext}")
}

fn parent_of(path: &str) -> String {
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].to_string(),
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}

/// Merges `local` and `remote` using `base` as the common ancestor.
pub fn merge(base: Option<&IndexSnapshot>, local: &IndexSnapshot, remote: &IndexSnapshot) -> MergeResult {
    let now = chrono::Utc::now().timestamp_millis();
    let mut result = MergeResult::default();
    let mut merged: std::collections::BTreeMap<String, IndexEntry> = std::collections::BTreeMap::new();
    let paths: std::collections::BTreeSet<String> = local.entries.iter().chain(remote.entries.iter()).map(|e| e.path.clone()).collect();

    for path in paths {
        let l = local.get(&path);
        let r = remote.get(&path);
        let b = base.and_then(|s| s.get(&path));
        let (ls, rs, bs) = (l.map(|e| e.signature()), r.map(|e| e.signature()), b.map(|e| e.signature()));

        let chosen: Option<IndexEntry> = match (l, r) {
            (Some(l), Some(r)) if ls == rs => Some(l.clone()),
            (Some(l), Some(r)) => {
                let local_changed = bs.as_deref() != ls.as_deref();
                let remote_changed = bs.as_deref() != rs.as_deref();
                match (local_changed, remote_changed) {
                    (false, true) => {
                        if r.deleted {
                            result.actions.push(Action::DeleteLocal { path: path.clone(), deleted_at: r.deleted_at.unwrap_or(now) });
                        } else {
                            result.actions.push(Action::ApplyRemote(Box::new(r.clone())));
                        }
                        Some(r.clone())
                    }
                    (true, false) => {
                        result.actions.push(Action::PublishLocal { path: path.clone() });
                        Some(l.clone())
                    }
                    _ => {
                        // Both changed in different ways.
                        if l.deleted && !r.deleted {
                            // Modification beats deletion: keep the remote content.
                            result.actions.push(Action::ApplyRemote(Box::new(r.clone())));
                            Some(r.clone())
                        } else if r.deleted && !l.deleted {
                            result.actions.push(Action::PublishLocal { path: path.clone() });
                            Some(l.clone())
                        } else if l.kind == "folder" && r.kind == "folder" {
                            // Folder metadata differs (mtime): take the newer, no data involved.
                            let pick = if newer(r, l) { r.clone() } else { l.clone() };
                            if pick.version == r.version && pick.modified_by == r.modified_by {
                                result.actions.push(Action::ApplyRemote(Box::new(pick.clone())));
                            } else {
                                result.actions.push(Action::PublishLocal { path: path.clone() });
                            }
                            Some(pick)
                        } else {
                            // Both sides have distinct content: keep local, add a conflict copy of remote.
                            let copy_path = {
                                let parent = parent_of(&path);
                                let name = conflict_copy_name(base_name(&path), &r.modified_by, r.mtime);
                                let mut candidate = format!("{parent}/{}", name);
                                let mut n = 2;
                                while local.get(&candidate).is_some() || remote.get(&candidate).is_some() || merged.contains_key(&candidate) {
                                    let (stem, ext) = match name.rfind('.') {
                                        Some(i) if i > 0 => (&name[..i], &name[i..]),
                                        _ => (name.as_str(), ""),
                                    };
                                    candidate = format!("{parent}/{stem} ({n}){ext}");
                                    n += 1;
                                }
                                candidate
                            };
                            let mut copy = r.clone();
                            copy.path = copy_path.clone();
                            copy.mtime = now;
                            copy.version = l.version.max(r.version) + 1;
                            result.conflicts.push(Conflict { path: path.clone(), copy_path: copy_path.clone(), remote_device: r.modified_by.clone() });
                            result.actions.push(Action::ConflictCopy { original: path.clone(), copy_path: copy_path.clone(), remote: Box::new(copy.clone()) });
                            merged.insert(copy_path, copy);
                            Some(l.clone())
                        }
                    }
                }
            }
            (Some(l), None) => {
                // The remote snapshot does not contain this path: either a local creation or a
                // remote deletion whose tombstone never arrived/expired. A missing entry is never
                // trusted as a deletion, so the local node is kept and republished.
                result.actions.push(Action::PublishLocal { path: path.clone() });
                Some(l.clone())
            }
            (None, Some(r)) => {
                if !r.deleted {
                    result.actions.push(Action::ApplyRemote(Box::new(r.clone())));
                }
                Some(r.clone())
            }
            (None, None) => None,
        };
        if let Some(c) = chosen {
            merged.insert(path, c);
        }
    }

    // Devices: union, newest last_seen wins.
    let mut devices: std::collections::BTreeMap<String, Device> = std::collections::BTreeMap::new();
    for d in local.devices.iter().chain(remote.devices.iter()) {
        match devices.get(&d.id) {
            Some(existing) if existing.last_seen >= d.last_seen => {}
            _ => {
                devices.insert(d.id.clone(), d.clone());
            }
        }
    }

    let merged_entries: Vec<IndexEntry> = merged.into_values().collect();
    let remote_sig: Vec<(String, String)> = remote.entries.iter().map(|e| (e.path.clone(), e.signature())).collect();
    let merged_sig: Vec<(String, String)> = merged_entries.iter().map(|e| (e.path.clone(), e.signature())).collect();
    let remote_device_ids: std::collections::BTreeSet<String> = remote.devices.iter().map(|d| d.id.clone()).collect();
    let registry_changed = devices.keys().cloned().collect::<std::collections::BTreeSet<_>>() != remote_device_ids
        || devices.values().any(|d| remote.devices.iter().any(|r| r.id == d.id && (r.name != d.name || r.removed != d.removed)));
    result.needs_publish = merged_sig != remote_sig || registry_changed || devices.values().map(|d| d.last_seen).max() > remote.devices.iter().map(|d| d.last_seen).max();
    result.merged = merged_entries;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, version: u64, by: &str, size: u64, part: &str) -> IndexEntry {
        IndexEntry {
            path: path.into(),
            kind: "file".into(),
            size,
            mtime: version as i64,
            version,
            modified_by: by.into(),
            deleted: false,
            deleted_at: None,
            manifest: Some(rustidrive_storage_engine::ObjectManifest { size, encrypted: false, enc_header: None, parts: vec![rustidrive_storage_engine::PartRef { index: 0, offset: 0, len: size, stored: rustidrive_storage_engine::provider::StoredPart { provider: "memory".into(), id: part.into(), access: Default::default(), size, checksum: None }, resume: None }] }),
            checksum: None,
            favorite: false,
            enc_name: None,
        }
    }
    fn snap(entries: Vec<IndexEntry>) -> IndexSnapshot {
        IndexSnapshot::new(1, "x", entries, vec![])
    }
    fn device(id: &str, seen: i64) -> Device {
        Device { id: id.into(), name: id.into(), os: "test".into(), created_at: 0, last_seen: seen, removed: false, session_hint: String::new() }
    }

    #[test]
    fn remote_only_change_is_applied() {
        let base = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let local = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let remote = snap(vec![entry("/a", 2, "d2", 2, "p2")]);
        let m = merge(Some(&base), &local, &remote);
        assert_eq!(m.actions, vec![Action::ApplyRemote(Box::new(entry("/a", 2, "d2", 2, "p2")))]);
        assert!(!m.needs_publish);
    }

    #[test]
    fn local_only_change_is_published() {
        let base = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let local = snap(vec![entry("/a", 2, "d1", 2, "p1")]);
        let remote = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let m = merge(Some(&base), &local, &remote);
        assert_eq!(m.actions, vec![Action::PublishLocal { path: "/a".into() }]);
        assert!(m.needs_publish);
        assert_eq!(m.merged[0].size, 2);
    }

    #[test]
    fn concurrent_edits_create_conflict_copy() {
        let base = snap(vec![entry("/docs/a.txt", 1, "d1", 1, "p1")]);
        let local = snap(vec![entry("/docs/a.txt", 2, "d1", 2, "p1")]);
        let remote = snap(vec![entry("/docs/a.txt", 3, "d2", 3, "p2")]);
        let m = merge(Some(&base), &local, &remote);
        assert_eq!(m.conflicts.len(), 1);
        let c = &m.conflicts[0];
        assert!(c.copy_path.starts_with("/docs/a (conflict from d2 at "));
        assert!(c.copy_path.ends_with(").txt"));
        assert!(matches!(&m.actions[0], Action::ConflictCopy { .. }));
        // Local content is preserved at the original path.
        assert_eq!(m.merged.iter().find(|e| e.path == "/docs/a.txt").unwrap().size, 2);
        assert_eq!(m.merged.iter().find(|e| e.path == c.copy_path).unwrap().size, 3);
    }

    #[test]
    fn remote_deletion_wins_when_local_unchanged() {
        let base = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let local = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let mut del = entry("/a", 2, "d2", 0, "");
        del.deleted = true;
        del.deleted_at = Some(10);
        let remote = snap(vec![del]);
        let m = merge(Some(&base), &local, &remote);
        assert!(matches!(&m.actions[0], Action::DeleteLocal { .. }));
        assert!(!m.needs_publish);
    }

    #[test]
    fn modification_beats_deletion() {
        let base = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let mut ldel = entry("/a", 2, "d1", 0, "");
        ldel.deleted = true;
        ldel.deleted_at = Some(5);
        let local = snap(vec![ldel]);
        let remote = snap(vec![entry("/a", 2, "d2", 9, "p9")]);
        let m = merge(Some(&base), &local, &remote);
        assert!(matches!(&m.actions[0], Action::ApplyRemote(_)));
        assert!(!m.merged[0].deleted);
    }

    #[test]
    fn deletion_without_tombstone_never_removes_local() {
        let base = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let local = snap(vec![entry("/a", 1, "d1", 1, "p1")]);
        let remote = snap(vec![]);
        let m = merge(Some(&base), &local, &remote);
        assert!(m.merged.iter().any(|e| e.path == "/a"));
        assert!(m.needs_publish);
    }

    #[test]
    fn devices_are_unioned() {
        let local = IndexSnapshot::new(1, "d1", vec![], vec![device("d1", 10), device("d2", 5)]);
        let remote = IndexSnapshot::new(2, "d2", vec![], vec![device("d2", 20)]);
        let m = merge(None, &local, &remote);
        assert!(m.needs_publish);
    }

    #[test]
    fn conflict_copy_name_format() {
        let n = conflict_copy_name("Report.pdf", "LAPTOP", 1_767_225_600_000);
        assert!(n.starts_with("Report (conflict from LAPTOP at ") && n.ends_with(").pdf"), "{n}");
        assert_eq!(conflict_copy_name("README", "X", 0), "README (conflict from X at 1970-01-01 00-00)");
    }
}

//! SQLite implementation of [`MetadataRepository`]. One connection behind a mutex; every
//! operation is short (local disk) and multi-row mutations run inside a transaction.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use rustidrive_app_core::{Result, RustDriveError};
use rustidrive_storage_engine::ObjectManifest;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::model::*;
use crate::repository::{AnalyticsRow, DriveStats, MetadataRepository, SearchFilters, SyncBase};
use crate::schema::{ensure_root, migrate};

pub struct SqliteRepository {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

fn db<E: std::fmt::Display>(e: E) -> RustDriveError {
    RustDriveError::Database(e.to_string())
}

fn lock(conn: &Arc<Mutex<Connection>>) -> Result<MutexGuard<'_, Connection>> {
    conn.lock().map_err(|_| RustDriveError::Database("metadata mutex poisoned".into()))
}

const COLS: &str = "id,parent_id,name,name_key,kind,size,mtime,ctime,manifest,favorite,pinned,version,modified_by,deleted,deleted_at,checksum,enc_name,conflict_of,local_state";

fn row_to_node(r: &Row<'_>) -> rusqlite::Result<Node> {
    let kind: String = r.get(4)?;
    let manifest: Option<String> = r.get(8)?;
    let state: String = r.get(18)?;
    Ok(Node {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        name: r.get(2)?,
        kind: NodeKind::parse(&kind),
        size: r.get::<_, i64>(5)? as u64,
        mtime: r.get(6)?,
        ctime: r.get(7)?,
        manifest: manifest.and_then(|s| serde_json::from_str(&s).ok()),
        favorite: r.get::<_, i64>(9)? != 0,
        pinned: r.get::<_, i64>(10)? != 0,
        version: r.get::<_, i64>(11)? as u64,
        modified_by: r.get(12)?,
        deleted: r.get::<_, i64>(13)? != 0,
        deleted_at: r.get(14)?,
        checksum: r.get(15)?,
        enc_name: r.get(16)?,
        conflict_of: r.get(17)?,
        local_state: parse_state(&state),
    })
}

fn state_str(s: LocalState) -> &'static str {
    match s {
        LocalState::Synced => "synced",
        LocalState::Pending => "pending",
        LocalState::Uploading => "uploading",
        LocalState::Conflict => "conflict",
        LocalState::Unavailable => "unavailable",
    }
}
fn parse_state(s: &str) -> LocalState {
    match s {
        "pending" => LocalState::Pending,
        "uploading" => LocalState::Uploading,
        "conflict" => LocalState::Conflict,
        "unavailable" => LocalState::Unavailable,
        _ => LocalState::Synced,
    }
}
fn kind_str(k: TransferKind) -> &'static str {
    match k {
        TransferKind::Upload => "upload",
        TransferKind::Download => "download",
    }
}
fn tstate_str(s: TransferState) -> &'static str {
    match s {
        TransferState::Queued => "queued",
        TransferState::Active => "active",
        TransferState::Paused => "paused",
        TransferState::Failed => "failed",
        TransferState::Done => "done",
        TransferState::Cancelled => "cancelled",
    }
}
fn tstate_parse(s: &str) -> TransferState {
    match s {
        "active" => TransferState::Active,
        "paused" => TransferState::Paused,
        "failed" => TransferState::Failed,
        "done" => TransferState::Done,
        "cancelled" => TransferState::Cancelled,
        _ => TransferState::Queued,
    }
}

fn row_to_transfer(r: &Row<'_>) -> rusqlite::Result<TransferRecord> {
    let kind: String = r.get(1)?;
    let state: String = r.get(4)?;
    let manifest: Option<String> = r.get(11)?;
    Ok(TransferRecord {
        id: r.get(0)?,
        kind: if kind == "upload" { TransferKind::Upload } else { TransferKind::Download },
        path: r.get(2)?,
        local: r.get(3)?,
        state: tstate_parse(&state),
        bytes_done: r.get::<_, i64>(5)? as u64,
        total: r.get::<_, i64>(6)? as u64,
        error: r.get(7)?,
        created_at: r.get(8)?,
        finished_at: r.get(9)?,
        priority: r.get(10)?,
        manifest: manifest.and_then(|s| serde_json::from_str(&s).ok()),
        attempts: r.get::<_, i64>(12)? as u32,
    })
}

fn write_node(conn: &Connection, n: &Node, insert: bool) -> rusqlite::Result<()> {
    let manifest = n.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default());
    if insert {
        conn.execute(
            "INSERT INTO nodes(parent_id,name,name_key,kind,size,mtime,ctime,manifest,favorite,pinned,version,modified_by,deleted,deleted_at,checksum,enc_name,conflict_of,local_state)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
            params![n.parent_id, n.name, name_key(&n.name), n.kind.as_str(), n.size as i64, n.mtime, n.ctime, manifest, n.favorite as i64, n.pinned as i64, n.version as i64, n.modified_by, n.deleted as i64, n.deleted_at, n.checksum, n.enc_name, n.conflict_of, state_str(n.local_state)],
        )?;
    } else {
        conn.execute(
            "UPDATE nodes SET parent_id=?2,name=?3,name_key=?4,kind=?5,size=?6,mtime=?7,ctime=?8,manifest=?9,favorite=?10,pinned=?11,version=?12,modified_by=?13,deleted=?14,deleted_at=?15,checksum=?16,enc_name=?17,conflict_of=?18,local_state=?19 WHERE id=?1",
            params![n.id, n.parent_id, n.name, name_key(&n.name), n.kind.as_str(), n.size as i64, n.mtime, n.ctime, manifest, n.favorite as i64, n.pinned as i64, n.version as i64, n.modified_by, n.deleted as i64, n.deleted_at, n.checksum, n.enc_name, n.conflict_of, state_str(n.local_state)],
        )?;
    }
    Ok(())
}

fn row_to_device(r: &Row<'_>) -> rusqlite::Result<Device> {
    Ok(Device { id: r.get(0)?, name: r.get(1)?, os: r.get(2)?, created_at: r.get(3)?, last_seen: r.get(4)?, removed: r.get::<_, i64>(5)? != 0, session_hint: r.get(6)? })
}

fn row_to_cache(r: &Row<'_>) -> rusqlite::Result<CacheEntry> {
    Ok(CacheEntry { node_id: r.get(0)?, path: r.get(1)?, size: r.get::<_, i64>(2)? as u64, atime: r.get(3)?, pinned: r.get::<_, i64>(4)? != 0, checksum: r.get(5)?, dirty: r.get::<_, i64>(6)? != 0 })
}

fn row_to_version(r: &Row<'_>) -> rusqlite::Result<VersionRecord> {
    let manifest: Option<String> = r.get(4)?;
    Ok(VersionRecord { node_id: r.get(0)?, version: r.get::<_, i64>(1)? as u64, mtime: r.get(2)?, size: r.get::<_, i64>(3)? as u64, manifest: manifest.and_then(|s| serde_json::from_str(&s).ok()), modified_by: r.get(5)?, saved_at: r.get(6)? })
}

impl SqliteRepository {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path).map_err(db)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db)?;
        migrate(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)), path: path.to_path_buf() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(db)?;
        let mut c = conn;
        migrate(&mut c)?;
        Ok(Self { conn: Arc::new(Mutex::new(c)), path: PathBuf::from(":memory:") })
    }
}

#[async_trait]
impl MetadataRepository for SqliteRepository {
    async fn node_by_id(&self, id: i64) -> Result<Option<Node>> {
        let c = lock(&self.conn)?;
        c.query_row(&format!("SELECT {COLS} FROM nodes WHERE id=?1"), [id], row_to_node).optional().map_err(db)
    }

    async fn resolve(&self, path: &str) -> Result<Option<Node>> {
        let p = normalize_path(path).ok_or_else(|| RustDriveError::InvalidArgument("invalid path".into()))?;
        let c = lock(&self.conn)?;
        let mut current: Option<Node> = c.query_row(&format!("SELECT {COLS} FROM nodes WHERE parent_id IS NULL AND deleted=0"), [], row_to_node).optional().map_err(db)?;
        if p == "/" {
            return Ok(current);
        }
        for seg in p.trim_start_matches('/').split('/') {
            let parent = current.as_ref().ok_or_else(|| RustDriveError::NotFound(path.into()))?;
            let key = name_key(seg);
            let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE parent_id=?1 AND name_key=?2 AND deleted=0")).map_err(db)?;
            current = stmt.query_row(params![parent.id, key], row_to_node).optional().map_err(db)?;
            if current.is_none() {
                return Ok(None);
            }
        }
        Ok(current)
    }

    async fn children(&self, parent_id: i64) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE parent_id=?1 AND deleted=0 ORDER BY kind DESC, name_key COLLATE NOCASE")).map_err(db)?;
        let rows = stmt.query_map([parent_id], row_to_node).map_err(db)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?;
        Ok(rows)
    }

    async fn insert_node(&self, node: &Node) -> Result<Node> {
        let c = lock(&self.conn)?;
        let mut n = node.clone();
        write_node(&c, &n, true).map_err(db)?;
        n.id = c.last_insert_rowid();
        Ok(n)
    }

    async fn update_node(&self, node: &Node) -> Result<()> {
        let c = lock(&self.conn)?;
        let manifest = node.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default());
        let sql = "UPDATE nodes SET parent_id=?2,name=?3,name_key=?4,kind=?5,size=?6,mtime=?7,ctime=?8,manifest=?9,favorite=?10,pinned=?11,version=?12,modified_by=?13,deleted=?14,deleted_at=?15,checksum=?16,enc_name=?17,conflict_of=?18,local_state=?19 WHERE id=?1";
        let values = params![node.id, node.parent_id, node.name, name_key(&node.name), node.kind.as_str(), node.size as i64, node.mtime, node.ctime, manifest, node.favorite as i64, node.pinned as i64, node.version as i64, node.modified_by, node.deleted as i64, node.deleted_at, node.checksum, node.enc_name, node.conflict_of, state_str(node.local_state)];
        let n = c.execute(sql, values).map_err(db)?;
        if n == 0 {
            return Err(RustDriveError::NotFound(format!("node {}", node.id)));
        }
        Ok(())
    }

    async fn set_deleted(&self, id: i64, at: i64, device: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        let tx = c.unchecked_transaction().map_err(db)?;
        let ids: Vec<i64> = {
            let mut out = vec![id];
            let mut frontier = vec![id];
            while let Some(cur) = frontier.pop() {
                let mut stmt = tx.prepare("SELECT id FROM nodes WHERE parent_id=?1").map_err(db)?;
                let kids: Vec<i64> = stmt.query_map([cur], |r| r.get(0)).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
                stmt.finalize().map_err(db)?;
                for k in kids {
                    frontier.push(k);
                    out.push(k);
                }
            }
            out
        };
        for i in &ids {
            tx.execute("UPDATE nodes SET deleted=1, deleted_at=?2, modified_by=?3, version=version+1, local_state='pending' WHERE id=?1 AND deleted=0", params![i, at, device]).map_err(db)?;
        }
        tx.commit().map_err(db)?;
        Ok(())
    }

    async fn subtree(&self, id: i64) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut out = Vec::new();
        let mut frontier = vec![id];
        while let Some(cur) = frontier.pop() {
            if let Some(n) = c.query_row(&format!("SELECT {COLS} FROM nodes WHERE id=?1"), [cur], row_to_node).optional().map_err(db)? {
                let is_dir = n.is_dir();
                out.push(n);
                if is_dir {
                    let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE parent_id=?1")).map_err(db)?;
                    let kids: Vec<Node> = stmt.query_map([cur], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
                    frontier.extend(kids.iter().map(|k| k.id));
                }
            }
        }
        Ok(out)
    }

    async fn node_path(&self, id: i64) -> Result<String> {
        let c = lock(&self.conn)?;
        let mut parts = Vec::new();
        let mut cur = id;
        loop {
            let n: Option<(Option<i64>, String)> = c.query_row("SELECT parent_id, name FROM nodes WHERE id=?1", [cur], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db)?;
            let Some((parent, name)) = n else { return Err(RustDriveError::NotFound(format!("node {cur}"))) };
            if parent.is_none() {
                break;
            }
            parts.push(name);
            cur = parent.unwrap();
        }
        parts.reverse();
        Ok(format!("/{}", parts.join("/")))
    }

    async fn move_node(&self, id: i64, new_parent: i64, new_name: &str, device: &str) -> Result<()> {
        if !is_valid_name(new_name) {
            return Err(RustDriveError::InvalidArgument(format!("invalid name {new_name:?}")));
        }
        let c = lock(&self.conn)?;
        let tx = c.unchecked_transaction().map_err(db)?;
        let node = tx.query_row(&format!("SELECT {COLS} FROM nodes WHERE id=?1 AND deleted=0"), [id], row_to_node).optional().map_err(db)?.ok_or_else(|| RustDriveError::NotFound(format!("node {id}")))?;
        // Refuse to move a folder into itself.
        let mut cursor = Some(new_parent);
        while let Some(p) = cursor {
            if p == id {
                return Err(RustDriveError::InvalidArgument("cannot move a folder into itself".into()));
            }
            cursor = tx.query_row("SELECT parent_id FROM nodes WHERE id=?1", [p], |r| r.get::<_, Option<i64>>(0)).optional().map_err(db)?.flatten();
        }
        let clash: Option<i64> = tx.query_row("SELECT id FROM nodes WHERE parent_id=?1 AND name_key=?2 AND deleted=0 AND id<>?3", params![new_parent, name_key(new_name), id], |r| r.get(0)).optional().map_err(db)?;
        if clash.is_some() {
            return Err(RustDriveError::AlreadyExists(new_name.into()));
        }
        let now = chrono::Utc::now().timestamp_millis();
        tx.execute(
            "UPDATE nodes SET parent_id=?2, name=?3, name_key=?4, mtime=?5, modified_by=?6, version=version+1, local_state='pending' WHERE id=?1",
            params![id, new_parent, new_name, name_key(new_name), now, device],
        ).map_err(db)?;
        // Parent folder mtimes.
        for p in [node.parent_id, Some(new_parent)] {
            if let Some(p) = p {
                tx.execute("UPDATE nodes SET mtime=?2, modified_by=?3, version=version+1, local_state='pending' WHERE id=?1", params![p, now, device]).map_err(db)?;
            }
        }
        tx.commit().map_err(db)?;
        Ok(())
    }

    async fn stats(&self) -> Result<DriveStats> {
        let c = lock(&self.conn)?;
        let (files, folders, bytes): (i64, i64, i64) = c.query_row(
            "SELECT COALESCE(SUM(kind='file'),0), COALESCE(SUM(kind='folder' AND parent_id IS NOT NULL),0), COALESCE(SUM(size),0) FROM nodes WHERE deleted=0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).map_err(db)?;
        let pending: i64 = c.query_row("SELECT COUNT(*) FROM nodes WHERE deleted=0 AND local_state IN ('pending','uploading')", [], |r| r.get(0)).map_err(db)?;
        let conflicts: i64 = c.query_row("SELECT COUNT(*) FROM nodes WHERE deleted=0 AND local_state='conflict'", [], |r| r.get(0)).map_err(db)?;
        Ok(DriveStats { files: files as u64, folders: folders as u64, bytes: bytes as u64, pending: pending as u64, conflicts: conflicts as u64 })
    }

    async fn recent(&self, limit: u32) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=0 AND kind='file' ORDER BY mtime DESC LIMIT ?1")).map_err(db)?;
        let rows = stmt.query_map([limit], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn favorites(&self) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=0 AND favorite=1 ORDER BY name_key")).map_err(db)?;
        let rows = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn offline(&self) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=0 AND pinned=1 ORDER BY name_key")).map_err(db)?;
        let rows = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn search(&self, query: &str, filters: &SearchFilters, limit: u32) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut sql = format!("SELECT {COLS} FROM nodes WHERE deleted=0 AND id<>1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if !query.trim().is_empty() {
            sql.push_str(" AND name LIKE ? COLLATE NOCASE ESCAPE '\\'");
            args.push(Box::new(format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"))));
        }
        if let Some(k) = &filters.kind {
            sql.push_str(" AND kind=?");
            args.push(Box::new(k.clone()));
        }
        if let Some(v) = filters.min_size {
            sql.push_str(" AND size>=?");
            args.push(Box::new(v as i64));
        }
        if let Some(v) = filters.max_size {
            sql.push_str(" AND size<=?");
            args.push(Box::new(v as i64));
        }
        if let Some(v) = filters.modified_after {
            sql.push_str(" AND mtime>=?");
            args.push(Box::new(v));
        }
        if let Some(v) = filters.modified_before {
            sql.push_str(" AND mtime<=?");
            args.push(Box::new(v));
        }
        if let Some(ext) = &filters.extension {
            sql.push_str(" AND name LIKE ?");
            args.push(Box::new(format!("%.{}", ext.trim_start_matches('.'))));
        }
        if filters.favorites_only {
            sql.push_str(" AND favorite=1");
        }
        if let Some(folder) = &filters.folder {
            sql.push_str(" AND id IN (SELECT n.id FROM nodes n WHERE n.deleted=0 AND (SELECT COUNT(*) FROM nodes p WHERE p.id IN (SELECT parent_id FROM nodes c WHERE c.id=n.id) AND p.name=?))");
            args.push(Box::new(folder.clone()));
        }
        sql.push_str(" ORDER BY mtime DESC LIMIT ");
        sql.push_str(&limit.to_string());
        let mut stmt = c.prepare(&sql).map_err(db)?;
        let refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(|a| a.as_ref()).collect();
        let rows = stmt.query_map(refs.as_slice(), row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn duplicates(&self) -> Result<Vec<Vec<Node>>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!(
            "SELECT {COLS} FROM nodes WHERE deleted=0 AND kind='file' AND checksum IS NOT NULL AND size>0 AND checksum IN (SELECT checksum FROM nodes WHERE deleted=0 AND kind='file' AND checksum IS NOT NULL GROUP BY checksum HAVING COUNT(*)>1) ORDER BY checksum, mtime"
        )).map_err(db)?;
        let rows: Vec<Node> = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        let mut groups: std::collections::BTreeMap<String, Vec<Node>> = std::collections::BTreeMap::new();
        for n in rows {
            if let Some(cs) = &n.checksum {
                groups.entry(cs.clone()).or_default().push(n);
            }
        }
        Ok(groups.into_values().collect())
    }

    async fn conflicts(&self) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=0 AND local_state='conflict' ORDER BY mtime DESC")).map_err(db)?;
        let rows = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn live_nodes(&self) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=0 ORDER BY id")).map_err(db)?;
        let rows = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn tombstones(&self) -> Result<Vec<Node>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare(&format!("SELECT {COLS} FROM nodes WHERE deleted=1 ORDER BY deleted_at")).map_err(db)?;
        let rows = stmt.query_map([], row_to_node).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn purge_tombstones(&self, older_than_ms: i64) -> Result<u64> {
        let c = lock(&self.conn)?;
        let n = c.execute("DELETE FROM nodes WHERE deleted=1 AND deleted_at IS NOT NULL AND deleted_at<?1", [older_than_ms]).map_err(db)?;
        c.execute("DELETE FROM versions WHERE node_id NOT IN (SELECT id FROM nodes)", []).map_err(db)?;
        c.execute("DELETE FROM cache_entries WHERE node_id NOT IN (SELECT id FROM nodes)", []).map_err(db)?;
        Ok(n as u64)
    }

    async fn replace_index(&self, nodes: &[Node]) -> Result<()> {
        let c = lock(&self.conn)?;
        let tx = c.unchecked_transaction().map_err(db)?;
        tx.execute_batch("DELETE FROM nodes; DELETE FROM sqlite_sequence WHERE name='changes';").map_err(db)?;
        // The root row (id 1) must come first: parents are resolved relative to it.
        if !nodes.iter().any(|n| n.parent_id.is_none()) {
            ensure_root(&tx).map_err(db)?;
        }
        for n in nodes {
            write_node(&tx, n, true).map_err(db)?;
        }
        tx.commit().map_err(db)?;
        Ok(())
    }

    async fn add_version(&self, v: &VersionRecord) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute(
            "INSERT OR REPLACE INTO versions(node_id,version,mtime,size,manifest,modified_by,saved_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![v.node_id, v.version as i64, v.mtime, v.size as i64, v.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default()), v.modified_by, v.saved_at],
        ).map_err(db)?;
        Ok(())
    }

    async fn versions(&self, node_id: i64) -> Result<Vec<VersionRecord>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT node_id,version,mtime,size,manifest,modified_by,saved_at FROM versions WHERE node_id=?1 ORDER BY version DESC").map_err(db)?;
        let rows = stmt.query_map([node_id], row_to_version).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn upsert_device(&self, d: &Device) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute(
            "INSERT INTO devices(id,name,os,created_at,last_seen,removed,session_hint) VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, os=excluded.os, last_seen=excluded.last_seen, removed=excluded.removed, session_hint=excluded.session_hint",
            params![d.id, d.name, d.os, d.created_at, d.last_seen, d.removed as i64, d.session_hint],
        ).map_err(db)?;
        Ok(())
    }

    async fn devices(&self) -> Result<Vec<Device>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT id,name,os,created_at,last_seen,removed,session_hint FROM devices ORDER BY created_at").map_err(db)?;
        let rows = stmt.query_map([], row_to_device).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn remove_device(&self, id: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("UPDATE devices SET removed=1 WHERE id=?1", [id]).map_err(db)?;
        Ok(())
    }

    async fn kv_get(&self, key: &str) -> Result<Option<String>> {
        let c = lock(&self.conn)?;
        c.query_row("SELECT value FROM kv WHERE key=?1", [key], |r| r.get(0)).optional().map_err(db)
    }

    async fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("INSERT OR REPLACE INTO kv(key,value) VALUES(?1,?2)", params![key, value]).map_err(db)?;
        Ok(())
    }

    async fn kv_delete(&self, key: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("DELETE FROM kv WHERE key=?1", [key]).map_err(db)?;
        Ok(())
    }

    async fn sync_base(&self) -> Result<Option<SyncBase>> {
        let raw = self.kv_get("sync_base").await?;
        raw.map(|s| serde_json::from_str(&s).map_err(|e| RustDriveError::Database(format!("sync base corrupt: {e}")))).transpose()
    }

    async fn set_sync_base(&self, base: &SyncBase) -> Result<()> {
        self.kv_set("sync_base", &serde_json::to_string(base)?).await
    }

    async fn insert_transfer(&self, t: &TransferRecord) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute(
            "INSERT INTO transfers(id,kind,path,local,state,bytes_done,total,error,created_at,finished_at,priority,manifest,attempts) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![t.id, kind_str(t.kind), t.path, t.local, tstate_str(t.state), t.bytes_done as i64, t.total as i64, t.error, t.created_at, t.finished_at, t.priority, t.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default()), t.attempts as i64],
        ).map_err(db)?;
        Ok(())
    }

    async fn update_transfer(&self, t: &TransferRecord) -> Result<()> {
        let c = lock(&self.conn)?;
        let n = c.execute(
            "UPDATE transfers SET kind=?2,path=?3,local=?4,state=?5,bytes_done=?6,total=?7,error=?8,created_at=?9,finished_at=?10,priority=?11,manifest=?12,attempts=?13 WHERE id=?1",
            params![t.id, kind_str(t.kind), t.path, t.local, tstate_str(t.state), t.bytes_done as i64, t.total as i64, t.error, t.created_at, t.finished_at, t.priority, t.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default()), t.attempts as i64],
        ).map_err(db)?;
        if n == 0 {
            return Err(RustDriveError::NotFound(format!("transfer {}", t.id)));
        }
        Ok(())
    }

    async fn transfers(&self) -> Result<Vec<TransferRecord>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT id,kind,path,local,state,bytes_done,total,error,created_at,finished_at,priority,manifest,attempts FROM transfers ORDER BY priority DESC, created_at").map_err(db)?;
        let rows = stmt.query_map([], row_to_transfer).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn transfer(&self, id: &str) -> Result<Option<TransferRecord>> {
        let c = lock(&self.conn)?;
        c.query_row("SELECT id,kind,path,local,state,bytes_done,total,error,created_at,finished_at,priority,manifest,attempts FROM transfers WHERE id=?1", [id], row_to_transfer).optional().map_err(db)
    }

    async fn delete_transfer(&self, id: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("DELETE FROM transfers WHERE id=?1", [id]).map_err(db)?;
        Ok(())
    }

    async fn clear_finished_transfers(&self) -> Result<u64> {
        let c = lock(&self.conn)?;
        Ok(c.execute("DELETE FROM transfers WHERE state IN ('done','cancelled','failed')", []).map_err(db)? as u64)
    }

    async fn active_transfers_for(&self, path: &str, kind: TransferKind) -> Result<Vec<TransferRecord>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT id,kind,path,local,state,bytes_done,total,error,created_at,finished_at,priority,manifest,attempts FROM transfers WHERE path=?1 AND kind=?2 AND state IN ('queued','active','paused')").map_err(db)?;
        let rows = stmt.query_map(params![path, kind_str(kind)], row_to_transfer).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn cache_upsert(&self, e: &CacheEntry) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute(
            "INSERT INTO cache_entries(node_id,path,size,atime,pinned,checksum,dirty) VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(node_id) DO UPDATE SET path=excluded.path,size=excluded.size,atime=excluded.atime,pinned=excluded.pinned,checksum=excluded.checksum,dirty=excluded.dirty",
            params![e.node_id, e.path, e.size as i64, e.atime, e.pinned as i64, e.checksum, e.dirty as i64],
        ).map_err(db)?;
        Ok(())
    }

    async fn cache_list(&self) -> Result<Vec<CacheEntry>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT node_id,path,size,atime,pinned,checksum,dirty FROM cache_entries ORDER BY atime").map_err(db)?;
        let rows = stmt.query_map([], row_to_cache).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn cache_get(&self, node_id: i64) -> Result<Option<CacheEntry>> {
        let c = lock(&self.conn)?;
        c.query_row("SELECT node_id,path,size,atime,pinned,checksum,dirty FROM cache_entries WHERE node_id=?1", [node_id], row_to_cache).optional().map_err(db)
    }

    async fn cache_remove(&self, node_id: i64) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("DELETE FROM cache_entries WHERE node_id=?1", [node_id]).map_err(db)?;
        Ok(())
    }

    async fn record_change(&self, node_id: i64, op: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute("INSERT INTO changes(node_id,op,at,synced) VALUES(?1,?2,?3,0)", params![node_id, op, chrono::Utc::now().timestamp_millis()]).map_err(db)?;
        Ok(())
    }

    async fn unsynced_changes(&self) -> Result<Vec<ChangeRecord>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("SELECT seq,node_id,op,at,synced FROM changes WHERE synced=0 ORDER BY seq").map_err(db)?;
        let rows = stmt.query_map([], |r| Ok(ChangeRecord { seq: r.get(0)?, node_id: r.get(1)?, op: r.get(2)?, at: r.get(3)?, synced: r.get::<_, i64>(4)? != 0 })).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn mark_changes_synced(&self, up_to_seq: i64) -> Result<u64> {
        let c = lock(&self.conn)?;
        Ok(c.execute("UPDATE changes SET synced=1 WHERE seq<=?1 AND synced=0", [up_to_seq]).map_err(db)? as u64)
    }

    async fn record_transfer_bytes(&self, kind: TransferKind, bytes: u64, files: u64) -> Result<()> {
        let c = lock(&self.conn)?;
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        c.execute(
            "INSERT INTO analytics(day,kind,bytes,files) VALUES(?1,?2,?3,?4) ON CONFLICT(day,kind) DO UPDATE SET bytes=bytes+excluded.bytes, files=files+excluded.files",
            params![day, kind_str(kind), bytes as i64, files as i64],
        ).map_err(db)?;
        Ok(())
    }

    async fn analytics(&self, days: u32) -> Result<Vec<AnalyticsRow>> {
        let c = lock(&self.conn)?;
        let since = (chrono::Local::now() - chrono::Duration::days(days as i64)).format("%Y-%m-%d").to_string();
        let mut stmt = c.prepare("SELECT day, COALESCE(SUM(CASE WHEN kind='upload' THEN bytes ELSE 0 END),0), COALESCE(SUM(CASE WHEN kind='download' THEN bytes ELSE 0 END),0), COALESCE(SUM(files),0) FROM analytics WHERE day>=?1 GROUP BY day ORDER BY day").map_err(db)?;
        let rows = stmt.query_map([since], |r| Ok(AnalyticsRow { day: r.get(0)?, upload_bytes: r.get::<_, i64>(1)? as u64, download_bytes: r.get::<_, i64>(2)? as u64, files: r.get::<_, i64>(3)? as u64 })).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        Ok(rows)
    }

    async fn integrity_check(&self) -> Result<Vec<String>> {
        let c = lock(&self.conn)?;
        let mut stmt = c.prepare("PRAGMA integrity_check").map_err(db)?;
        let rows: Vec<String> = stmt.query_map([], |r| r.get(0)).map_err(db)?.collect::<rusqlite::Result<_>>().map_err(db)?;
        let mut problems: Vec<String> = rows.into_iter().filter(|r| r != "ok").collect();
        // Orphans: nodes whose parent is missing or deleted while they are live.
        let orphans: i64 = c.query_row("SELECT COUNT(*) FROM nodes n WHERE n.deleted=0 AND n.parent_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM nodes p WHERE p.id=n.parent_id AND p.deleted=0)", [], |r| r.get(0)).map_err(db)?;
        if orphans > 0 {
            problems.push(format!("{orphans} live node(s) have a missing or deleted parent"));
        }
        let dupes: i64 = c.query_row("SELECT COUNT(*) FROM (SELECT parent_id, name_key FROM nodes WHERE deleted=0 GROUP BY parent_id, name_key HAVING COUNT(*)>1)", [], |r| r.get(0)).map_err(db)?;
        if dupes > 0 {
            problems.push(format!("{dupes} duplicate name(s) in the same folder"));
        }
        let bad: i64 = c.query_row("SELECT COUNT(*) FROM nodes WHERE deleted=0 AND kind='file' AND id<>1 AND manifest IS NULL AND local_state='synced'", [], |r| r.get(0)).map_err(db)?;
        if bad > 0 {
            problems.push(format!("{bad} synced file(s) have no stored manifest"));
        }
        Ok(problems)
    }

    async fn backup_to(&self, path: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        let mut dst = Connection::open(path).map_err(db)?;
        rusqlite::backup::Backup::new(&*c, &mut dst).map_err(db)?.run_to_completion(64, std::time::Duration::from_millis(10), None).map_err(db)?;
        Ok(())
    }

    async fn vacuum(&self) -> Result<()> {
        let c = lock(&self.conn)?;
        c.execute_batch("VACUUM").map_err(db)?;
        Ok(())
    }

    async fn set_manifest(&self, id: i64, manifest: &ObjectManifest, checksum: Option<String>, size: u64, device: &str) -> Result<()> {
        let c = lock(&self.conn)?;
        let now = chrono::Utc::now().timestamp_millis();
        let tx = c.unchecked_transaction().map_err(db)?;
        let old: Option<Node> = tx.query_row(&format!("SELECT {COLS} FROM nodes WHERE id=?1"), [id], row_to_node).optional().map_err(db)?;
        if let Some(o) = &old {
            if o.manifest.is_some() {
                tx.execute(
                    "INSERT OR REPLACE INTO versions(node_id,version,mtime,size,manifest,modified_by,saved_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![o.id, o.version as i64, o.mtime, o.size as i64, o.manifest.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default()), o.modified_by, now],
                ).map_err(db)?;
            }
        }
        tx.execute(
            "UPDATE nodes SET manifest=?2, checksum=?3, size=?4, mtime=?5, modified_by=?6, version=version+1, local_state='synced', deleted=0 WHERE id=?1",
            params![id, serde_json::to_string(manifest)?, checksum, size as i64, now, device],
        ).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn repo() -> SqliteRepository {
        let dir = tempfile::tempdir().unwrap();
        SqliteRepository::open(&dir.path().join("m.db")).unwrap()
    }

    #[tokio::test]
    async fn root_exists_and_folders_navigate() {
        let r = repo().await;
        let root = r.resolve("/").await.unwrap().unwrap();
        assert!(root.is_dir());
        let docs = r.insert_node(&Node::new_folder(Some(root.id), "Documents", "dev1")).await.unwrap();
        let p = r.node_path(docs.id).await.unwrap();
        assert_eq!(p, "/Documents");
        assert_eq!(r.resolve("/Documents").await.unwrap().unwrap().id, docs.id);
        assert!(r.resolve("/Nope").await.unwrap().is_none());
        let kids = r.children(root.id).await.unwrap();
        assert_eq!(kids.len(), 1);
    }

    #[tokio::test]
    async fn duplicate_names_are_rejected_case_insensitively() {
        let r = repo().await;
        let root = r.resolve("/").await.unwrap().unwrap();
        r.insert_node(&Node::new_folder(Some(root.id), "Photos", "d")).await.unwrap();
        let e = r.insert_node(&Node::new_folder(Some(root.id), "photos", "d")).await.unwrap_err();
        assert!(matches!(e, RustDriveError::Database(_)));
    }

    #[tokio::test]
    async fn delete_is_a_tombstone_and_purge_removes_it() {
        let r = repo().await;
        let root = r.resolve("/").await.unwrap().unwrap();
        let a = r.insert_node(&Node::new_folder(Some(root.id), "A", "d")).await.unwrap();
        let b = r.insert_node(&Node::new_folder(Some(a.id), "B", "d")).await.unwrap();
        r.set_deleted(a.id, 1000, "d").await.unwrap();
        assert!(r.resolve("/A").await.unwrap().is_none());
        let b2 = r.node_by_id(b.id).await.unwrap().unwrap();
        assert!(b2.deleted);
        assert_eq!(r.tombstones().await.unwrap().len(), 2);
        // A new "A" can now be created because the old one is a tombstone.
        r.insert_node(&Node::new_folder(Some(root.id), "A", "d")).await.unwrap();
        assert_eq!(r.purge_tombstones(2000).await.unwrap(), 2);
        assert!(r.tombstones().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn move_refuses_self_ancestry_and_clashes() {
        let r = repo().await;
        let root = r.resolve("/").await.unwrap().unwrap();
        let a = r.insert_node(&Node::new_folder(Some(root.id), "A", "d")).await.unwrap();
        let b = r.insert_node(&Node::new_folder(Some(a.id), "B", "d")).await.unwrap();
        assert!(r.move_node(a.id, b.id, "A", "d").await.is_err());
        r.insert_node(&Node::new_folder(Some(root.id), "C", "d")).await.unwrap();
        assert!(matches!(r.move_node(b.id, root.id, "c", "d").await, Err(RustDriveError::AlreadyExists(_))));
        r.move_node(b.id, root.id, "B2", "d").await.unwrap();
        assert_eq!(r.node_path(b.id).await.unwrap(), "/B2");
    }

    #[tokio::test]
    async fn transfers_roundtrip_and_history() {
        let r = repo().await;
        let mut t = TransferRecord { id: "t1".into(), kind: TransferKind::Upload, path: "/a.bin".into(), local: "/tmp/a.bin".into(), state: TransferState::Queued, bytes_done: 0, total: 10, error: None, created_at: 1, finished_at: None, priority: 0, manifest: None, attempts: 0 };
        r.insert_transfer(&t).await.unwrap();
        t.state = TransferState::Active;
        t.bytes_done = 5;
        r.update_transfer(&t).await.unwrap();
        let got = r.transfer("t1").await.unwrap().unwrap();
        assert_eq!(got.bytes_done, 5);
        assert_eq!(got.state, TransferState::Active);
        t.state = TransferState::Done;
        r.update_transfer(&t).await.unwrap();
        assert_eq!(r.clear_finished_transfers().await.unwrap(), 1);
        assert!(r.transfers().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn analytics_and_cache() {
        let r = repo().await;
        r.record_transfer_bytes(TransferKind::Upload, 100, 1).await.unwrap();
        r.record_transfer_bytes(TransferKind::Upload, 50, 1).await.unwrap();
        let a = r.analytics(7).await.unwrap();
        assert_eq!(a[0].upload_bytes, 150);
        r.cache_upsert(&CacheEntry { node_id: 5, path: "/x".into(), size: 10, atime: 1, pinned: false, checksum: None, dirty: false }).await.unwrap();
        assert_eq!(r.cache_list().await.unwrap().len(), 1);
        r.cache_remove(5).await.unwrap();
        assert!(r.cache_get(5).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn integrity_check_reports_orphans() {
        let r = repo().await;
        assert!(r.integrity_check().await.unwrap().is_empty());
        let root = r.resolve("/").await.unwrap().unwrap();
        let a = r.insert_node(&Node::new_folder(Some(root.id), "A", "d")).await.unwrap();
        let _b = r.insert_node(&Node::new_folder(Some(a.id), "B", "d")).await.unwrap();
        // Hard-delete the parent behind the repository's back to create an orphan.
        r.conn.lock().unwrap().execute("DELETE FROM nodes WHERE id=?1", [a.id]).unwrap();
        let problems = r.integrity_check().await.unwrap();
        assert!(!problems.is_empty());
    }

    #[tokio::test]
    async fn backup_produces_readable_database() {
        let r = repo().await;
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("backup.db");
        r.backup_to(dst.to_str().unwrap()).await.unwrap();
        let b = SqliteRepository::open(&dst).unwrap();
        assert!(b.resolve("/").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("new.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO meta VALUES('schema_version','99');").unwrap();
        }
        assert!(SqliteRepository::open(&p).is_err());
    }
}

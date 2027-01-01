//! Schema and migrations. Each migration is idempotent and runs in a transaction.

use rustidrive_app_core::{Result, RustDriveError};
use rusqlite::{Connection, OptionalExtension};

pub const SCHEMA_VERSION: i64 = 1;

/// Creates the root folder if missing. Root has id 1, no parent, empty name.
pub(crate) fn ensure_root(conn: &Connection) -> rusqlite::Result<()> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM nodes WHERE parent_id IS NULL", [], |r| r.get(0))?;
    if n == 0 {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO nodes(parent_id, name, name_key, kind, mtime, ctime, modified_by, local_state) VALUES(NULL, '', '', 'folder', ?1, ?2, 'system', 'synced')",
            rusqlite::params![now, now],
        )?;
    }
    Ok(())
}

/// Applies pending migrations. Refuses databases written by a newer build.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL").map_err(|e| RustDriveError::Database(e.to_string()))?;
    conn.pragma_update(None, "synchronous", "NORMAL").map_err(|e| RustDriveError::Database(e.to_string()))?;
    conn.pragma_update(None, "foreign_keys", "ON").map_err(|e| RustDriveError::Database(e.to_string()))?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)").map_err(|e| RustDriveError::Database(e.to_string()))?;
    let current: Option<i64> = conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get::<_, String>(0)).optional()?.and_then(|s| s.parse().ok());
    if let Some(v) = current {
        if v > SCHEMA_VERSION {
            return Err(RustDriveError::Database(format!("database schema v{v} is newer than this build supports (v{SCHEMA_VERSION})")));
        }
    }
    let tx = conn.transaction().map_err(|e| RustDriveError::Database(e.to_string()))?;
    tx.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS nodes(
            id INTEGER PRIMARY KEY,
            parent_id INTEGER NULL,
            name TEXT NOT NULL,
            name_key TEXT NOT NULL,
            kind TEXT NOT NULL,
            size INTEGER NOT NULL DEFAULT 0,
            mtime INTEGER NOT NULL,
            ctime INTEGER NOT NULL,
            manifest TEXT NULL,
            favorite INTEGER NOT NULL DEFAULT 0,
            pinned INTEGER NOT NULL DEFAULT 0,
            version INTEGER NOT NULL DEFAULT 1,
            modified_by TEXT NOT NULL,
            deleted INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER NULL,
            checksum TEXT NULL,
            enc_name TEXT NULL,
            conflict_of INTEGER NULL,
            local_state TEXT NOT NULL DEFAULT 'synced'
        );
        CREATE UNIQUE INDEX IF NOT EXISTS nodes_live_name ON nodes(parent_id, name_key) WHERE deleted = 0;
        CREATE INDEX IF NOT EXISTS nodes_parent ON nodes(parent_id);
        CREATE INDEX IF NOT EXISTS nodes_checksum ON nodes(checksum) WHERE deleted = 0;
        CREATE INDEX IF NOT EXISTS nodes_mtime ON nodes(deleted, mtime);

        CREATE TABLE IF NOT EXISTS devices(
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            os TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            last_seen INTEGER NOT NULL,
            removed INTEGER NOT NULL DEFAULT 0,
            session_hint TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS transfers(
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            path TEXT NOT NULL,
            local TEXT NOT NULL,
            state TEXT NOT NULL,
            bytes_done INTEGER NOT NULL DEFAULT 0,
            total INTEGER NOT NULL DEFAULT 0,
            error TEXT NULL,
            created_at INTEGER NOT NULL,
            finished_at INTEGER NULL,
            priority INTEGER NOT NULL DEFAULT 0,
            manifest TEXT NULL,
            attempts INTEGER NOT NULL DEFAULT 0,
            node_id INTEGER NULL
        );
        CREATE INDEX IF NOT EXISTS transfers_state ON transfers(state);
        CREATE TABLE IF NOT EXISTS cache_entries(
            node_id INTEGER PRIMARY KEY,
            path TEXT NOT NULL,
            size INTEGER NOT NULL,
            atime INTEGER NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0,
            checksum TEXT NULL,
            dirty INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS versions(
            node_id INTEGER NOT NULL,
            version INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            size INTEGER NOT NULL,
            manifest TEXT NULL,
            modified_by TEXT NOT NULL,
            saved_at INTEGER NOT NULL,
            PRIMARY KEY(node_id, version)
        );
        CREATE TABLE IF NOT EXISTS changes(
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            node_id INTEGER NOT NULL,
            op TEXT NOT NULL,
            at INTEGER NOT NULL,
            synced INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS changes_unsynced ON changes(synced);
        CREATE TABLE IF NOT EXISTS analytics(
            day TEXT NOT NULL,
            kind TEXT NOT NULL,
            bytes INTEGER NOT NULL DEFAULT 0,
            files INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(day, kind)
        );
        "#,
    ).map_err(|e| RustDriveError::Database(e.to_string()))?;
    ensure_root(&tx).map_err(|e| RustDriveError::Database(e.to_string()))?;
    tx.execute("INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', ?1)", [SCHEMA_VERSION.to_string()]).map_err(|e| RustDriveError::Database(e.to_string()))?;
    tx.commit().map_err(|e| RustDriveError::Database(e.to_string()))?;
    Ok(())
}

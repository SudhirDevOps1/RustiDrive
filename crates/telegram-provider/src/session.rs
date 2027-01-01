//! File-backed MTProto session storage.
//!
//! Why not the `grammers-session` SQLite storage? It links its own bundled SQLite, which
//! collides with the application's `rusqlite` (bundled SQLite) on MSVC (duplicate `sqlite3_*`
//! symbols). This session keeps the same data as `MemorySession` and persists it as JSON with
//! atomic writes and owner-only permissions after every change.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use grammers_session::types::{DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
struct SessionFile {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<PeerInfo>,
    updates_state: UpdatesState,
}

#[derive(Debug)]
pub enum FileSessionError {
    Poisoned,
    Io(String),
    Serialize(String),
}

impl std::error::Error for FileSessionError {}

impl std::fmt::Display for FileSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileSessionError::Poisoned => write!(f, "session lock is poisoned"),
            FileSessionError::Io(e) => write!(f, "session io error: {e}"),
            FileSessionError::Serialize(e) => write!(f, "session serialization error: {e}"),
        }
    }
}

pub struct FileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
}

impl FileSession {
    /// Loads the session from `path` (a fresh session when the file does not exist yet).
    pub fn open(path: &Path) -> Result<Self, FileSessionError> {
        let data = match std::fs::read(path) {
            Ok(bytes) => {
                let f: SessionFile = serde_json::from_slice(&bytes).map_err(|e| FileSessionError::Serialize(e.to_string()))?;
                let mut d = SessionData::default();
                d.home_dc = f.home_dc;
                for o in f.dc_options {
                    d.dc_options.insert(o.id, o);
                }
                for p in f.peer_infos {
                    d.peer_infos.insert(p.id(), p);
                }
                d.updates_state = f.updates_state;
                d
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => SessionData::default(),
            Err(e) => return Err(FileSessionError::Io(e.to_string())),
        };
        Ok(Self { path: path.to_path_buf(), data: Mutex::new(data) })
    }

    fn persist(&self, data: &SessionData) -> Result<(), FileSessionError> {
        let f = SessionFile {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data.peer_infos.values().cloned().collect(),
            updates_state: data.updates_state.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&f).map_err(|e| FileSessionError::Serialize(e.to_string()))?;
        rustidrive_app_core::paths::atomic_write(&self.path, &bytes).map_err(|e| FileSessionError::Io(e.to_string()))?;
        protect(&self.path);
        Ok(())
    }

    /// Writes the current state to disk (also called by the runtime after every setter).
    pub fn save(&self) -> Result<(), FileSessionError> {
        let d = self.data.lock().map_err(|_| FileSessionError::Poisoned)?;
        self.persist(&d)
    }
}

fn protect(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

impl Session for FileSession {
    type Error = FileSessionError;

    fn home_dc_id(&self) -> Result<i32, FileSessionError> {
        Ok(self.data.lock().map_err(|_| FileSessionError::Poisoned)?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), FileSessionError>> {
        Box::pin(async move {
            let mut d = self.data.lock().map_err(|_| FileSessionError::Poisoned)?;
            d.home_dc = dc_id;
            self.persist(&d)
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, FileSessionError> {
        Ok(self.data.lock().map_err(|_| FileSessionError::Poisoned)?.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            let mut d = self.data.lock().map_err(|_| FileSessionError::Poisoned)?;
            d.dc_options.insert(dc_option.id, dc_option);
            self.persist(&d)
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, FileSessionError>> {
        Box::pin(async move { Ok(self.data.lock().map_err(|_| FileSessionError::Poisoned)?.peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), FileSessionError>> {
        Box::pin(async move {
            let mut d = self.data.lock().map_err(|_| FileSessionError::Poisoned)?;
            let entry = d.peer_infos.entry(peer.id()).or_insert_with(|| peer.clone());
            let _ = entry.extend_info(&peer);
            self.persist(&d)
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, FileSessionError>> {
        Box::pin(async move { Ok(self.data.lock().map_err(|_| FileSessionError::Poisoned)?.updates_state.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), FileSessionError>> {
        Box::pin(async move {
            let mut d = self.data.lock().map_err(|_| FileSessionError::Poisoned)?;
            match update {
                UpdateState::All(s) => d.updates_state = s,
                UpdateState::Primary { pts, date, seq } => {
                    d.updates_state.pts = pts;
                    d.updates_state.date = date;
                    d.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => d.updates_state.qts = qts,
            }
            self.persist(&d)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        {
            let s = FileSession::open(&path).unwrap();
            s.set_home_dc_id(4).await.unwrap();
            s.cache_peer(PeerInfo::self_user()).await.unwrap();
        }
        let s = FileSession::open(&path).unwrap();
        assert_eq!(s.home_dc_id().unwrap(), 4);
        assert!(s.peer(PeerId::self_user()).await.unwrap().is_some());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"{"));
    }
}

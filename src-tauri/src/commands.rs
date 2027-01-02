//! Tauri commands. Every command is a thin adapter over the Rust engines: validation in,
//! DTOs out, errors as redacted strings. No business logic lives here.

use std::sync::Arc;

use rustidrive_app_core::{redact, RustDriveError, Result, version};
use rustidrive_metadata_store::repository::SearchFilters;
use rustidrive_metadata_store::{LocalState, MetadataRepository, Node};
use tauri::Manager;
use rustidrive_storage_engine::StorageProvider;
use serde::Serialize;
use tauri::{Emitter, State};

use crate::state::AppState;

type CmdResult<T> = std::result::Result<T, String>;

fn err(e: RustDriveError) -> String {
    redact::redact(&e.to_string())
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NodeDto {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub parent: String,
    pub kind: String,
    pub size: u64,
    pub mtime: i64,
    pub ctime: i64,
    pub favorite: bool,
    pub offline: bool,
    pub cached: bool,
    pub status: String,
    pub version: u64,
    pub modified_by: String,
    pub checksum: Option<String>,
}

async fn dto(repo: &Arc<dyn MetadataRepository>, n: &Node, cached: bool) -> NodeDto {
    let path = repo.node_path(n.id).await.unwrap_or_else(|_| "/".into());
    NodeDto {
        id: n.id,
        parent: rustidrive_metadata_store::parent_path(&path),
        name: n.name.clone(),
        path,
        kind: n.kind.as_str().to_string(),
        size: n.size,
        mtime: n.mtime,
        ctime: n.ctime,
        favorite: n.favorite,
        offline: n.pinned,
        cached,
        status: match n.local_state {
            LocalState::Synced => "synced",
            LocalState::Pending => "pending",
            LocalState::Uploading => "uploading",
            LocalState::Conflict => "conflict",
            LocalState::Unavailable => "unavailable",
        }
        .to_string(),
        version: n.version,
        modified_by: n.modified_by.clone(),
        checksum: n.checksum.clone(),
    }
}

async fn dtos(s: &AppState, nodes: Vec<Node>) -> Vec<NodeDto> {
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        let cached = s.repo.cache_get(n.id).await.ok().flatten().is_some();
        out.push(dto(&s.repo, &n, cached).await);
    }
    out
}

async fn resolve(s: &AppState, path: &str) -> std::result::Result<Node, String> {
    s.repo.resolve(path).await.map_err(err)?.ok_or_else(|| format!("not found: {path}"))
}

// ------------------------------------------------------------------ account

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    state: &'static str,
    phone: Option<String>,
    user: Option<rustidrive_telegram_provider::UserInfo>,
    api_id: Option<i32>,
    provider: &'static str,
    channel_title: String,
    premium: bool,
}

#[tauri::command]
pub async fn account_status(s: State<'_, AppState>) -> CmdResult<AccountStatus> {
    let tg = s.telegram.read().expect("tg").clone();
    let settings = s.settings.read().expect("settings").clone();
    let (state, user) = match tg {
        Some(t) => match t.state().await {
            Ok(rustidrive_telegram_provider::AccountState::Ready { user }) => ("ready", Some(user)),
            _ => ("logged_out", None),
        },
        None => ("logged_out", None),
    };
    Ok(AccountStatus { state, phone: None, user, api_id: settings.api_id, provider: *s.provider_kind.read().expect("kind"), channel_title: settings.channel_title, premium: s.telegram_provider.read().expect("tgp").as_ref().map(|p| p.is_premium()).unwrap_or(false) })
}

/// Stores the Telegram application credentials the user obtained from my.telegram.org.
/// The hash is validated by Telegram before being saved and is never sent back to the UI.
#[tauri::command]
pub async fn account_set_api_id(s: State<'_, AppState>, api_id: i32, api_hash: Option<String>) -> CmdResult<()> {
    let mut settings = s.settings.write().expect("settings").clone();
    if let Some(h) = api_hash {
        settings.api_hash = Some(h.trim().to_string());
    }
    let hash = api_hash_of(&settings);
    rustidrive_telegram_provider::auth::validate_api_credentials(api_id, &hash).await.map_err(err)?;
    settings.api_id = Some(api_id);
    settings.save(&s.paths.settings_file()).map_err(err)?;
    *s.settings.write().expect("settings") = settings;
    Ok(())
}

fn api_hash_of(settings: &rustidrive_app_core::config::AppSettings) -> String {
    std::env::var("RUSTIDRIVE_API_HASH").ok().filter(|h| !h.is_empty()).or_else(|| settings.api_hash.clone()).unwrap_or_default()
}

#[tauri::command]
pub async fn account_request_code(s: State<'_, AppState>, phone: String) -> CmdResult<String> {
    let api_id = s.settings.read().expect("settings").api_id.ok_or("set api_id first")?;
    let hash = api_hash_of(&s.settings.read().expect("settings"));
    let (session, _) = rustidrive_telegram_provider::TelegramSession::open(&s.paths.session_file(), api_id, &hash).await.map_err(err)?;
    let session = Arc::new(session);
    let st = session.request_code(&phone).await.map_err(err)?;
    *s.telegram.write().expect("tg") = Some(session);
    Ok(format!("{st:?}"))
}

#[tauri::command]
pub async fn account_sign_in(s: State<'_, AppState>, code: String) -> CmdResult<String> {
    let tg = s.telegram.read().expect("tg").clone().ok_or("request a code first")?;
    let st = tg.sign_in(&code).await.map_err(err)?;
    if let rustidrive_telegram_provider::AccountState::Ready { .. } = st {
        finish_login(&s).await.map_err(err)?;
    }
    Ok(format!("{st:?}"))
}

#[tauri::command]
pub async fn account_check_password(s: State<'_, AppState>, password: String) -> CmdResult<String> {
    let tg = s.telegram.read().expect("tg").clone().ok_or("request a code first")?;
    let st = tg.check_password(&password).await.map_err(err)?;
    if let rustidrive_telegram_provider::AccountState::Ready { .. } = st {
        finish_login(&s).await.map_err(err)?;
    }
    Ok(format!("{st:?}"))
}

#[tauri::command]
pub async fn account_qr_start(s: State<'_, AppState>, app: tauri::AppHandle) -> CmdResult<()> {
    let api_id = s.settings.read().expect("settings").api_id.ok_or("set api_id first")?;
    let hash = api_hash_of(&s.settings.read().expect("settings"));
    let (session, _) = rustidrive_telegram_provider::TelegramSession::open(&s.paths.session_file(), api_id, &hash).await.map_err(err)?;
    let session = Arc::new(session);
    *s.telegram.write().expect("tg") = Some(Arc::clone(&session));
    let cancel = tokio_util::sync::CancellationToken::new();
    *s.qr_cancel.lock().expect("qr") = Some(cancel.clone());
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(4);
    let st_slot = Arc::clone(&session);
    let login = tokio::spawn(async move { st_slot.qr_login(tx, cancel).await });
    let app_qr = app.clone();
    tokio::spawn(async move {
        while let Some(url) = rx.recv().await {
            let _ = app_qr.emit("account://qr", url);
        }
    });
    tokio::spawn(async move {
        match login.await {
            Ok(Ok(rustidrive_telegram_provider::AccountState::Ready { user })) => {
                let s = app.state::<AppState>();
                if finish_login(&s).await.is_ok() {
                    let _ = app.emit("account://status", "ready");
                    let _ = app.emit("account://user", user);
                }
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                let _ = app.emit("account://error", err(e));
            }
            Err(j) => {
                let _ = app.emit("account://error", j.to_string());
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn account_qr_stop(s: State<'_, AppState>) -> CmdResult<()> {
    if let Some(c) = s.qr_cancel.lock().expect("qr").take() {
        c.cancel();
    }
    Ok(())
}

/// Switches the storage backend to the Telegram private channel and registers this device.
async fn finish_login(s: &AppState) -> Result<()> {
    let session = s.telegram.read().expect("tg").clone().ok_or_else(|| RustDriveError::Unauthorized("not logged in".into()))?;
    let provider = Arc::new(rustidrive_telegram_provider::TelegramProvider::new(session, None).await?);
    let title = s.settings.read().expect("settings").channel_title.clone();
    provider.ensure_channel(&title).await?;
    let cap = provider.capabilities().await?;
    s.set_provider(provider.clone() as Arc<dyn StorageProvider>, "telegram");
    *s.telegram_provider.write().expect("tgp") = Some(provider);
    let _ = cap;
    s.transfers.set_config(rustidrive_transfer_engine::TransferEngineConfig { max_concurrent: s.settings.read().expect("settings").max_concurrent as usize, requested_part_bytes: s.settings.read().expect("settings").part_size_mib * 1024 * 1024 });
    Ok(())
}

#[tauri::command]
pub async fn account_logout(s: State<'_, AppState>) -> CmdResult<()> {
    let tg = s.telegram.write().expect("tg").take();
    if let Some(tg) = tg {
        tg.logout().await.map_err(err)?;
    }
    *s.telegram_provider.write().expect("tgp") = None;
    let local = Arc::new(rustidrive_storage_engine::local::LocalProvider::new(s.paths.data_dir.join("local-store")).map_err(err)?);
    s.set_provider(local as Arc<dyn StorageProvider>, "local");
    Ok(())
}

#[derive(Serialize)]
pub struct SessionList {
    sessions: Vec<rustidrive_telegram_provider::SessionInfo>,
    note: String,
}

#[tauri::command]
pub async fn account_sessions(s: State<'_, AppState>) -> CmdResult<SessionList> {
    let tg = s.telegram.read().expect("tg").clone().ok_or("not logged in")?;
    let sessions = tg.list_sessions().await.map_err(err)?;
    Ok(SessionList { sessions, note: "Telegram → Settings → Devices lists every session. \"Terminate all other sessions\" below revokes everything except this one.".into() })
}

#[tauri::command]
pub async fn account_revoke_other_sessions(s: State<'_, AppState>) -> CmdResult<()> {
    let tg = s.telegram.read().expect("tg").clone().ok_or("not logged in")?;
    tg.revoke_other_sessions().await.map_err(err)
}

// ------------------------------------------------------------------ vault

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    created: bool,
    unlocked: bool,
    key_id: Option<String>,
    protect_names: bool,
    auto_lock_secs: Option<u64>,
}

#[tauri::command]
pub async fn vault_status(s: State<'_, AppState>) -> CmdResult<VaultStatus> {
    let v = s.vault.read().expect("vault").clone();
    let settings = s.settings.read().expect("settings").clone();
    Ok(VaultStatus { created: v.is_some(), unlocked: s.is_unlocked(), key_id: v.as_ref().map(|v| v.key_id.clone()), protect_names: settings.protect_names, auto_lock_secs: settings.auto_lock_secs })
}

#[tauri::command]
pub async fn vault_create(s: State<'_, AppState>, password: String, protect_names: bool) -> CmdResult<VaultStatus> {
    if s.vault.read().expect("vault").is_some() {
        return Err("a vault already exists; unlock it instead".into());
    }
    let (v, key) = rustidrive_encryption::Vault::create(&password).map_err(|e| e.to_string())?;
    v.save(&s.paths.vault_file()).map_err(|e| e.to_string())?;
    *s.key.lock().expect("key slot") = Some(key);
    *s.vault.write().expect("vault") = Some(v);
    let mut settings = s.settings.write().expect("settings").clone();
    settings.protect_names = protect_names;
    settings.save(&s.paths.settings_file()).map_err(err)?;
    *s.settings.write().expect("settings") = settings;
    vault_status_inner(&s)
}

fn vault_status_inner(s: &AppState) -> CmdResult<VaultStatus> {
    let v = s.vault.read().expect("vault").clone();
    let settings = s.settings.read().expect("settings").clone();
    Ok(VaultStatus { created: v.is_some(), unlocked: s.is_unlocked(), key_id: v.as_ref().map(|v| v.key_id.clone()), protect_names: settings.protect_names, auto_lock_secs: settings.auto_lock_secs })
}

#[tauri::command]
pub async fn vault_unlock(s: State<'_, AppState>, password: String) -> CmdResult<VaultStatus> {
    let v = s.vault.read().expect("vault").clone().ok_or("no vault exists")?;
    let key = v.unlock(&password).map_err(|e| e.to_string())?;
    *s.key.lock().expect("key slot") = Some(key);
    let _ = s.repo.kv_set("vault_unlocked_at", &chrono::Utc::now().timestamp_millis().to_string()).await;
    vault_status_inner(&s)
}

#[tauri::command]
pub async fn vault_lock(s: State<'_, AppState>) -> CmdResult<VaultStatus> {
    *s.key.lock().expect("key slot") = None;
    let _ = s.repo.kv_set("vault_unlocked_at", "0").await;
    vault_status_inner(&s)
}

#[tauri::command]
pub async fn vault_change_password(s: State<'_, AppState>, old: String, new: String) -> CmdResult<()> {
    let v = s.vault.read().expect("vault").clone().ok_or("no vault exists")?;
    let v2 = v.change_password(&old, &new).map_err(|e| e.to_string())?;
    v2.save(&s.paths.vault_file()).map_err(|e| e.to_string())?;
    *s.vault.write().expect("vault") = Some(v2);
    Ok(())
}

// ------------------------------------------------------------------ drive

#[tauri::command]
pub async fn drive_list(s: State<'_, AppState>, path: String) -> CmdResult<Vec<NodeDto>> {
    let dir = resolve(&s, &path).await?;
    if !dir.is_dir() {
        return Err("not a folder".into());
    }
    Ok(dtos(&s, s.repo.children(dir.id).await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_stat(s: State<'_, AppState>, path: String) -> CmdResult<NodeDto> {
    let n = resolve(&s, &path).await?;
    let cached = s.repo.cache_get(n.id).await.map_err(err)?.is_some();
    Ok(dto(&s.repo, &n, cached).await)
}

#[tauri::command]
pub async fn drive_mkdir(s: State<'_, AppState>, path: String) -> CmdResult<NodeDto> {
    let parent = rustidrive_metadata_store::parent_path(&path);
    let name = rustidrive_metadata_store::base_name(&path);
    if !rustidrive_metadata_store::is_valid_name(&name) {
        return Err(format!("invalid folder name {name:?}"));
    }
    let p = resolve(&s, &parent).await?;
    let n = s.repo.insert_node(&Node::new_folder(Some(p.id), &name, &s.device.id)).await.map_err(err)?;
    s.repo.record_change(n.id, "mkdir").await.map_err(err)?;
    drive_stat(s, path).await
}

#[tauri::command]
pub async fn drive_rename(s: State<'_, AppState>, path: String, new_name: String) -> CmdResult<()> {
    if !rustidrive_metadata_store::is_valid_name(&new_name) {
        return Err("invalid name: reserved characters, reserved device names or trailing dots are not allowed".into());
    }
    let n = resolve(&s, &path).await?;
    s.repo.move_node(n.id, n.parent_id.unwrap_or(1), &new_name, &s.device.id).await.map_err(err)?;
    s.repo.record_change(n.id, "rename").await.map_err(err)
}

#[tauri::command]
pub async fn drive_move(s: State<'_, AppState>, paths: Vec<String>, dest_dir: String) -> CmdResult<()> {
    let dest = resolve(&s, &dest_dir).await?;
    for p in paths {
        let n = resolve(&s, &p).await?;
        s.repo.move_node(n.id, dest.id, &n.name, &s.device.id).await.map_err(err)?;
        s.repo.record_change(n.id, "move").await.map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn drive_copy(s: State<'_, AppState>, paths: Vec<String>, dest_dir: String) -> CmdResult<()> {
    let dest = resolve(&s, &dest_dir).await?;
    for p in paths {
        let src = resolve(&s, &p).await?;
        if src.is_dir() {
            return Err("copying folders through the UI is not supported yet; move instead".into());
        }
        let mut copy = Node::new_folder(Some(dest.id), &src.name, &s.device.id);
        copy.kind = src.kind;
        copy.size = src.size;
        copy.manifest = src.manifest.clone();
        copy.checksum = src.checksum.clone();
        copy.mtime = src.mtime;
        copy.local_state = LocalState::Synced;
        let c = s.repo.insert_node(&copy).await.map_err(err)?;
        s.repo.record_change(c.id, "copy").await.map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn drive_delete(s: State<'_, AppState>, paths: Vec<String>) -> CmdResult<Vec<i64>> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut ids = Vec::new();
    for p in paths {
        let n = resolve(&s, &p).await?;
        s.repo.set_deleted(n.id, now, &s.device.id).await.map_err(err)?;
        s.repo.record_change(n.id, "delete").await.map_err(err)?;
        ids.push(n.id);
    }
    Ok(ids)
}

#[tauri::command]
pub async fn drive_restore(s: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<()> {
    for id in ids {
        if let Some(n) = s.repo.node_by_id(id).await.map_err(err)? {
            let mut n = n;
            n.deleted = false;
            n.deleted_at = None;
            n.version += 1;
            n.modified_by = s.device.id.clone();
            n.local_state = LocalState::Pending;
            s.repo.update_node(&n).await.map_err(err)?;
            s.repo.record_change(id, "restore").await.map_err(err)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn drive_favorite(s: State<'_, AppState>, path: String, favorite: bool) -> CmdResult<()> {
    let mut n = resolve(&s, &path).await?;
    n.favorite = favorite;
    s.repo.update_node(&n).await.map_err(err)
}

#[tauri::command]
pub async fn drive_pin_offline(s: State<'_, AppState>, path: String, pinned: bool) -> CmdResult<()> {
    let mut n = resolve(&s, &path).await?;
    n.pinned = pinned;
    s.repo.update_node(&n).await.map_err(err)?;
    let cache = s.cache.read().expect("cache").clone();
    cache.set_pinned(n.id, pinned).await.map_err(err)
}

#[tauri::command]
pub async fn drive_search(s: State<'_, AppState>, query: String, filters: Option<SearchFilters>) -> CmdResult<Vec<NodeDto>> {
    Ok(dtos(&s, s.repo.search(&query, &filters.unwrap_or_default(), 500).await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_recent(s: State<'_, AppState>) -> CmdResult<Vec<NodeDto>> {
    Ok(dtos(&s, s.repo.recent(50).await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_favorites(s: State<'_, AppState>) -> CmdResult<Vec<NodeDto>> {
    Ok(dtos(&s, s.repo.favorites().await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_offline(s: State<'_, AppState>) -> CmdResult<Vec<NodeDto>> {
    Ok(dtos(&s, s.repo.offline().await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_conflicts(s: State<'_, AppState>) -> CmdResult<Vec<NodeDto>> {
    Ok(dtos(&s, s.repo.conflicts().await.map_err(err)?).await)
}

#[tauri::command]
pub async fn drive_resolve_conflict(s: State<'_, AppState>, path: String, keep: String) -> CmdResult<()> {
    let mut n = resolve(&s, &path).await?;
    match keep.as_str() {
        "local" | "remote" | "both" => {}
        _ => return Err("keep must be local, remote or both".into()),
    }
    n.local_state = LocalState::Synced;
    s.repo.update_node(&n).await.map_err(err)
}

#[derive(Serialize)]
pub struct ChecksumResult {
    ok: bool,
    expected: Option<String>,
    actual: String,
}

#[tauri::command]
pub async fn drive_check_checksum(s: State<'_, AppState>, path: String) -> CmdResult<ChecksumResult> {
    let n = resolve(&s, &path).await?;
    let m = n.manifest.clone().ok_or("file has no stored content")?;
    let store = s.store.read().expect("store").clone();
    let actual = store.checksum_plain(&m, s.master_key().as_ref()).await.map_err(err)?;
    let ok = n.checksum.as_ref().map(|e| e.eq_ignore_ascii_case(&actual)).unwrap_or(true);
    let mut n = n;
    n.checksum = Some(actual.clone());
    s.repo.update_node(&n).await.map_err(err)?;
    Ok(ChecksumResult { ok, expected: n.checksum, actual })
}

#[tauri::command]
pub async fn drive_duplicates(s: State<'_, AppState>) -> CmdResult<Vec<Vec<NodeDto>>> {
    let groups = s.repo.duplicates().await.map_err(err)?;
    let mut out = Vec::new();
    for g in groups {
        out.push(dtos(&s, g).await);
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    used_bytes: u64,
    file_count: u64,
    folder_count: u64,
    provider: &'static str,
    part_limit_bytes: u64,
    premium: bool,
    note: String,
}

#[tauri::command]
pub async fn storage_overview(s: State<'_, AppState>) -> CmdResult<StorageOverview> {
    let stats = s.repo.stats().await.map_err(err)?;
    let caps = { let store = s.store.read().expect("store").clone(); store.provider().capabilities().await.map_err(err)? };
    Ok(StorageOverview { used_bytes: stats.bytes, file_count: stats.files, folder_count: stats.folders, provider: caps_note(&caps), part_limit_bytes: caps.max_part_bytes, premium: caps.premium, note: caps.note })
}

fn caps_note(c: &rustidrive_storage_engine::Capabilities) -> &'static str {
    if c.premium { "telegram-premium" } else if c.range_reads && c.max_part_bytes < u64::MAX / 8 { "telegram" } else { "local" }
}

// ------------------------------------------------------------------ transfers

#[tauri::command]
pub async fn transfers_list(s: State<'_, AppState>) -> CmdResult<Vec<rustidrive_metadata_store::TransferRecord>> {
    s.transfers.list().await.map_err(err)
}

#[tauri::command]
pub async fn transfer_upload(s: State<'_, AppState>, paths: Vec<String>, dest_dir: String, recursive: Option<bool>) -> CmdResult<Vec<rustidrive_metadata_store::TransferRecord>> {
    let mut out = Vec::new();
    for p in paths {
        out.extend(s.transfers.enqueue_upload(&p, &dest_dir, recursive.unwrap_or(true), 0).await.map_err(err)?);
    }
    Ok(out)
}

#[tauri::command]
pub async fn transfer_download(s: State<'_, AppState>, path: String, dest: String) -> CmdResult<rustidrive_metadata_store::TransferRecord> {
    s.transfers.enqueue_download(&path, &dest, 0).await.map_err(err)
}

macro_rules! transfer_cmd {
    ($name:ident, $method:ident) => {
        #[tauri::command]
        pub async fn $name(s: State<'_, AppState>, id: String) -> CmdResult<()> {
            s.transfers.$method(&id).await.map_err(err)
        }
    };
}
transfer_cmd!(transfer_pause, pause);
transfer_cmd!(transfer_resume, resume);
transfer_cmd!(transfer_cancel, cancel);
transfer_cmd!(transfer_retry, retry);

#[tauri::command]
pub async fn transfer_set_priority(s: State<'_, AppState>, id: String, priority: i32) -> CmdResult<()> {
    s.transfers.set_priority(&id, priority).await.map_err(err)
}

#[tauri::command]
pub async fn transfers_clear_finished(s: State<'_, AppState>) -> CmdResult<u64> {
    s.transfers.clear_finished().await.map_err(err)
}

#[derive(Serialize)]
pub struct SpeedSample {
    t: i64,
    up: u64,
    down: u64,
}

#[tauri::command]
pub async fn transfers_speed_history(s: State<'_, AppState>) -> CmdResult<Vec<SpeedSample>> {
    let rows = s.repo.analytics(1).await.map_err(err)?;
    Ok(rows.into_iter().map(|r| SpeedSample { t: chrono::Utc::now().timestamp_millis(), up: r.upload_bytes, down: r.download_bytes }).collect())
}

// ------------------------------------------------------------------ cache / sync / mount

#[tauri::command]
pub async fn cache_stats(s: State<'_, AppState>) -> CmdResult<rustidrive_cache_engine::engine::CacheStats> {
    let cache = s.cache.read().expect("cache").clone();
    cache.stats().await.map_err(err)
}

#[tauri::command]
pub async fn cache_clear(s: State<'_, AppState>) -> CmdResult<u64> {
    let cache = s.cache.read().expect("cache").clone();
    cache.clear().await.map_err(err)
}

#[derive(Serialize)]
pub struct CacheVerify {
    ok: bool,
    corrupt: Vec<i64>,
}

#[tauri::command]
pub async fn cache_verify(s: State<'_, AppState>) -> CmdResult<CacheVerify> {
    let cache = s.cache.read().expect("cache").clone();
    let corrupt = cache.verify().await.map_err(err)?;
    Ok(CacheVerify { ok: corrupt.is_empty(), corrupt })
}

#[tauri::command]
pub async fn cache_set_limit(s: State<'_, AppState>, bytes: u64) -> CmdResult<()> {
    let mut settings = s.settings.write().expect("settings").clone();
    settings.cache_limit_bytes = bytes;
    if !settings.validate().is_empty() {
        return Err("cache limit must be at least 64 MB".into());
    }
    settings.save(&s.paths.settings_file()).map_err(err)?;
    *s.settings.write().expect("settings") = settings;
    let cache = s.cache.read().expect("cache").clone();
    cache.set_limit(bytes);
    cache.enforce_limit().await.map_err(err)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    last_sync: Option<i64>,
    in_progress: bool,
    pending_changes: usize,
    devices: Vec<rustidrive_metadata_store::Device>,
    revision: Option<u64>,
    provider: &'static str,
}

#[tauri::command]
pub async fn sync_status(s: State<'_, AppState>) -> CmdResult<SyncStatus> {
    let pending = s.repo.unsynced_changes().await.map_err(err)?.len();
    let devices = s.repo.devices().await.map_err(err)?;
    let provider = *s.provider_kind.read().expect("kind");
    Ok(SyncStatus { last_sync: *s.last_sync.read().expect("sync"), in_progress: false, pending_changes: pending, devices, revision: *s.sync_revision.read().expect("rev"), provider })
}

pub fn build_sync_pub(s: &AppState) -> Result<Arc<rustidrive_sync_engine::SyncEngine>> {
    build_sync(s)
}

fn build_sync(s: &AppState) -> Result<Arc<rustidrive_sync_engine::SyncEngine>> {
    let repo = s.repo.clone();
    Ok(Arc::new(rustidrive_sync_engine::SyncEngine::new(repo, s.store.read().expect("store").clone(), crate::state::key_source(&s.key), device_record(&s.device))))
}

/// True when a vault was created and is currently locked.
fn vault_exists_and_locked(s: &AppState) -> bool {
    s.vault.read().map(|v| v.is_some()).unwrap_or(false) && !s.is_unlocked()
}

/// Sync publishes the file index to the channel. With a vault that is locked, the index would
/// go out as plaintext names, so sync waits for an unlock instead. Without a vault there is
/// nothing to protect and sync proceeds.
fn require_unlocked_vault(s: &AppState) -> CmdResult<()> {
    if vault_exists_and_locked(s) {
        return Err("vault_locked: unlock the vault before syncing".into());
    }
    Ok(())
}

fn device_record(d: &rustidrive_app_core::device::Device) -> rustidrive_metadata_store::Device {
    rustidrive_metadata_store::Device { id: d.id.clone(), name: d.name.clone(), os: rustidrive_app_core::device::os_name(), created_at: 0, last_seen: chrono::Utc::now().timestamp_millis(), removed: false, session_hint: "RustiDrive".into() }
}

#[tauri::command]
pub async fn sync_now(s: State<'_, AppState>, app: tauri::AppHandle) -> CmdResult<rustidrive_sync_engine::SyncReport> {
    require_unlocked_vault(&s)?;
    let engine = build_sync(&s).map_err(err)?;
    let report = engine.run().await.map_err(err)?;
    *s.last_sync.write().expect("sync") = Some(report.finished_at);
    *s.sync_revision.write().expect("rev") = Some(report.revision);
    let _ = app.emit("sync://status", "done");
    Ok(report)
}

#[tauri::command]
pub async fn sync_rebuild_index(s: State<'_, AppState>) -> CmdResult<rustidrive_sync_engine::SyncReport> {
    let engine = build_sync(&s).map_err(err)?;
    engine.rebuild_from_remote().await.map_err(err)
}

#[tauri::command]
pub async fn devices_remove(s: State<'_, AppState>, id: String) -> CmdResult<()> {
    s.repo.remove_device(&id).await.map_err(err)
}

#[tauri::command]
pub async fn mount_status(s: State<'_, AppState>) -> CmdResult<rustidrive_filesystem::MountStatus> {
    let mounted = s.mount.lock().expect("mount").is_some();
    let settings = s.settings.read().expect("settings").clone();
    let error = s.mount_error.read().expect("mount error").clone();
    Ok(rustidrive_filesystem::MountStatus { mounted, mount_point: mount_point_display(&settings), backend: backend_name(), error })
}

fn backend_name() -> String {
    if cfg!(windows) { "winfsp".into() } else { "fuse".into() }
}

fn mount_point_display(settings: &rustidrive_app_core::config::AppSettings) -> String {
    if cfg!(windows) { format!("{}:\\", settings.drive_letter) } else { settings.mount_point.clone() }
}

#[tauri::command]
pub async fn mount_drive(s: State<'_, AppState>) -> CmdResult<rustidrive_filesystem::MountStatus> {
    if s.mount.lock().expect("mount").is_some() {
        return Err("already mounted".into());
    }
    let settings = s.settings.read().expect("settings").clone();
    let backend = Arc::new(rustidrive_filesystem::backend::DriveBackend::new(s.repo.clone(), s.store.read().expect("store").clone(), s.transfers.clone(), s.cache.read().expect("cache").clone(), crate::state::key_source(&s.key), s.device.id.clone()));
    let result = crate::mount::mount_backend(backend, &settings).await;
    match result {
        Ok(fs) => {
            let status = fs.status.clone();
            *s.mount.lock().expect("mount") = Some(fs);
            *s.mount_error.write().expect("mount error") = None;
            Ok(status)
        }
        Err(e) => {
            let message = err(e);
            *s.mount_error.write().expect("mount error") = Some(message.clone());
            Err(message)
        }
    }
}

#[tauri::command]
pub async fn unmount_drive(s: State<'_, AppState>) -> CmdResult<()> {
    if let Some(fs) = s.mount.lock().expect("mount").take() {
        fs.unmount().map_err(err)?;
    }
    Ok(())
}

// ------------------------------------------------------------------ settings

#[tauri::command]
pub async fn settings_get(s: State<'_, AppState>) -> CmdResult<rustidrive_app_core::config::AppSettings> {
    let mut settings = s.settings.read().expect("settings").clone();
    settings.api_hash = None;
    Ok(settings)
}

#[tauri::command]
pub async fn settings_set(s: State<'_, AppState>, settings: rustidrive_app_core::config::AppSettings) -> CmdResult<Vec<String>> {
    let mut settings = settings;
    let issues = settings.validate();
    // The UI never receives the api_hash, so keep the stored one when the payload lacks it.
    if settings.api_hash.is_none() {
        settings.api_hash = s.settings.read().expect("settings").api_hash.clone();
    }
    if !issues.is_empty() {
        return Ok(issues);
    }
    let old = s.settings.read().expect("settings").clone();
    settings.save(&s.paths.settings_file()).map_err(err)?;
    *s.settings.write().expect("settings") = settings.clone();
    s.cache.read().expect("cache").set_limit(settings.cache_limit_bytes);
    s.transfers.set_config(rustidrive_transfer_engine::TransferEngineConfig { max_concurrent: settings.max_concurrent as usize, requested_part_bytes: settings.part_size_mib * 1024 * 1024 });
    s.transfers.up_limiter.set_limit(settings.upload_limit_bps);
    s.transfers.down_limiter.set_limit(settings.download_limit_bps);
    if settings.start_minimized != old.start_minimized {
        let _ = rustidrive_platform::autostart::set_enabled("RustiDrive", "dev.rustidrive.app", settings.start_minimized, settings.start_minimized);
    }
    Ok(Vec::new())
}

#[tauri::command]
pub async fn autostart_set(enabled: bool, minimized: Option<bool>) -> CmdResult<bool> {
    rustidrive_platform::autostart::set_enabled("RustiDrive", "dev.rustidrive.app", minimized.unwrap_or(false), enabled).map_err(err)?;
    Ok(rustidrive_platform::autostart::is_enabled("RustiDrive", "dev.rustidrive.app").map_err(err)?)
}

#[tauri::command]
pub async fn settings_export(s: State<'_, AppState>) -> CmdResult<String> {
    let mut settings = s.settings.read().expect("settings").clone();
    settings.api_hash = None;
    serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn settings_import(s: State<'_, AppState>, json: String) -> CmdResult<Vec<String>> {
    let settings: rustidrive_app_core::config::AppSettings = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    settings_set(s, settings).await
}

// ------------------------------------------------------------------ diagnostics / update / app

#[tauri::command]
pub async fn diag_report(s: State<'_, AppState>) -> CmdResult<String> {
    let mount = s.mount.lock().expect("mount").as_ref().map(|m| Ok(m.status.mount_point.clone()));
    let store = s.store.read().expect("store").clone();
    let report = rustidrive_diagnostics::build_report(&s.repo, &store, &s.paths.log_dir, mount).await;
    Ok(rustidrive_diagnostics::render_text(&report))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    os: String,
    arch: String,
    provider: &'static str,
    device_id: String,
}

#[tauri::command]
pub async fn app_info(s: State<'_, AppState>) -> CmdResult<AppInfo> {
    Ok(AppInfo { version: version::VERSION.into(), os: rustidrive_app_core::device::os_name(), arch: std::env::consts::ARCH.into(), provider: *s.provider_kind.read().expect("kind"), device_id: s.device.id.clone() })
}

#[tauri::command]
pub async fn update_check(s: State<'_, AppState>) -> CmdResult<rustidrive_update_engine::UpdateCheck> {
    let (owner, repo) = update_repo()?;
    let check = rustidrive_update_engine::check_latest(&owner, &repo).await.map_err(err)?;
    *s.last_update.write().expect("update") = check.update.clone();
    Ok(check)
}

fn update_repo() -> CmdResult<(String, String)> {
    rustidrive_update_engine::parse_repo(crate::REPO_URL).ok_or_else(|| "repository URL is not configured".to_string())
}

#[derive(Serialize, Clone)]
pub struct UpdateProgress {
    fraction: f64,
    state: String,
    message: String,
}

#[tauri::command]
pub async fn update_install(s: State<'_, AppState>, app: tauri::AppHandle) -> CmdResult<()> {
    let info = s.last_update.read().expect("update").clone().ok_or("check for updates first")?;
    let (owner, repo) = update_repo()?;
    let (part, final_) = rustidrive_update_engine::installer_paths("RustiDrive");
    let app2 = app.clone();
    let progress: rustidrive_update_engine::ProgressCallback = Arc::new(move |f| {
        let _ = app2.emit("update://progress", f);
    });
    let _ = app.emit("update://state", UpdateProgress { fraction: 0.0, state: "downloading".into(), message: format!("Downloading {}…", info.asset_name) });
    let path = match rustidrive_update_engine::download_installer(&info.asset_url, &owner, &repo, &part, &final_, Some(progress)).await {
        Ok(p) => p,
        Err(e) => {
            let message = err(e);
            let _ = app.emit("update://state", UpdateProgress { fraction: 0.0, state: "failed".into(), message: message.clone() });
            return Err(message);
        }
    };
    rustidrive_update_engine::launch_installer(&path).map_err(err)?;
    let _ = app.emit("update://state", UpdateProgress { fraction: 1.0, state: "installing".into(), message: "Installer started; RustiDrive will restart after the upgrade.".into() });
    // Give the installer a moment to take over, then release every lock (tray, mount) and exit.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    crate::shutdown::graceful(&app);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MountHealth {
    winfsp_found: bool,
    fuse_available: bool,
    detail: String,
}

#[tauri::command]
pub async fn mount_health() -> CmdResult<MountHealth> {
    #[cfg(windows)]
    {
        let found = rustidrive_filesystem::winfs::winfsp_installed();
        return Ok(MountHealth { winfsp_found: found, fuse_available: false, detail: if found { "WinFsp detected".into() } else { "WinFsp is not installed. Install it from https://winfsp.dev/rel/; no restart is needed, just mount again.".into() } });
    }
    #[cfg(not(windows))]
    {
        let fuse = std::path::Path::new("/dev/fuse").exists();
        Ok(MountHealth { winfsp_found: false, fuse_available: fuse, detail: if fuse { "FUSE device present".into() } else { "/dev/fuse is missing: install fuse3 (Linux) or macFUSE (macOS) and make sure your user can use it".into() } })
    }
}

/// Thumbnail for a cached image (safe preview). Only images are rendered.
#[tauri::command]
pub async fn preview_thumbnail(s: State<'_, AppState>, path: String) -> CmdResult<Option<String>> {
    if vault_exists_and_locked(&s) {
        return Ok(None);
    }
    let n = resolve(&s, &path).await?;
    if !rustidrive_thumbnail_engine::is_previewable(&n.name) || n.size > 32 * 1024 * 1024 {
        return Ok(None);
    }
    let cache = s.cache.read().expect("cache").clone();
    let store = s.store.read().expect("store").clone();
    let data = cache.read_range(&n, &store, s.master_key().as_ref(), 0, n.size).await.map_err(err)?;
    let thumb = rustidrive_thumbnail_engine::make_thumbnail(&data, 256).map_err(err)?;
    use base64::Engine;
    Ok(Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(thumb))))
}

#[cfg(test)]
mod dto_tests {
    //! The UI reads these documents by their camelCase keys (frontend/src/lib/types.ts). A struct
    //! without `rename_all` serialises snake_case and the UI silently shows "undefined".
    use super::*;

    fn keys<T: serde::Serialize>(v: &T) -> Vec<String> {
        let obj = serde_json::to_value(v).unwrap();
        let mut k: Vec<String> = obj.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    }

    #[test]
    fn storage_overview_uses_camel_case() {
        let v = StorageOverview { used_bytes: 1, file_count: 2, folder_count: 3, provider: "local", part_limit_bytes: 4, premium: false, note: String::new() };
        assert_eq!(keys(&v), ["fileCount", "folderCount", "note", "partLimitBytes", "premium", "provider", "usedBytes"]);
    }

    #[test]
    fn mount_health_and_app_info_use_camel_case() {
        let h = MountHealth { winfsp_found: true, fuse_available: false, detail: String::new() };
        assert_eq!(keys(&h), ["detail", "fuseAvailable", "winfspFound"]);
        let i = AppInfo { version: "1".into(), os: "windows".into(), arch: "x86_64".into(), provider: "local", device_id: "d".into() };
        assert_eq!(keys(&i), ["arch", "deviceId", "os", "provider", "version"]);
    }

    #[test]
    fn no_dto_key_is_snake_case() {
        for k in keys(&StorageOverview { used_bytes: 0, file_count: 0, folder_count: 0, provider: "x", part_limit_bytes: 0, premium: false, note: String::new() })
            .into_iter()
            .chain(keys(&VaultStatus { created: false, unlocked: false, key_id: None, protect_names: false, auto_lock_secs: None }))
            .chain(keys(&SyncStatus { last_sync: None, in_progress: false, pending_changes: 0, devices: vec![], revision: None, provider: "x" }))
        {
            assert!(!k.contains('_'), "snake_case key {k} leaked to the UI");
        }
    }
}

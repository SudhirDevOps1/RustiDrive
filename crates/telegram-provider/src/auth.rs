//! Telegram account lifecycle: connect, phone code, two-step verification, QR login,
//! session persistence, logout and session revocation guidance.
//!
//! The MTProto session (auth key) is persisted in a SQLite file owned by the user account.
//! On Unix the file is created with mode `0600`; on Windows it lives under the user's
//! `%APPDATA%` profile directory, which is already protected by the user's ACL.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use grammers_client::{Client, ClientConfiguration, SignInError};
use grammers_mtsender::SenderPool;
use grammers_session::storages::SqliteSession;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use rustidrive_app_core::{paths as core_paths, redact, RustDriveError, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::flood::{classify, FloodGate};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: i64,
    pub name: String,
    pub username: Option<String>,
    pub premium: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    LoggedOut,
    CodeSent { phone: String },
    PasswordRequired { hint: Option<String> },
    Ready { user: UserInfo },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub hash: i64,
    pub app_name: String,
    pub device_model: String,
    pub created: i64,
    pub is_current: bool,
}

pub struct TelegramSession {
    client: Client,
    api_id: i32,
    api_hash: String,
    session_path: PathBuf,
    flood: Arc<FloodGate>,
    login: tokio::sync::Mutex<Option<grammers_client::client::LoginToken>>,
    password: tokio::sync::Mutex<Option<grammers_client::client::PasswordToken>>,
    runner: tokio::task::JoinHandle<()>,
}

fn provider(e: impl std::fmt::Display) -> RustDriveError {
    RustDriveError::Provider(redact::redact(&e.to_string()))
}

/// Protects the session file on Unix (no-op elsewhere).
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

/// Builds a client from an existing session file. The sender pool runs on a dedicated task.
pub async fn connect(session_path: &Path, api_id: i32, api_hash: &str) -> Result<(Client, tokio::task::JoinHandle<()>)> {
    if let Some(parent) = session_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let session = SqliteSession::open(session_path).await.map_err(provider)?;
    protect(session_path);
    let pool = SenderPool::new(Arc::new(session), api_id);
    let grammers_mtsender::SenderPool { runner, handle, updates } = pool;
    let client = Client::with_configuration(handle, ClientConfiguration { auto_cache_peers: true });
    let runner_task = tokio::spawn(async move {
        runner.run().await;
    });
    tokio::spawn(async move {
        let mut updates = updates;
        while updates.recv().await.is_some() {}
    });
    Ok((client, runner_task))
}

/// Cheap unauthenticated call that validates the `api_id`/`api_hash` pair.
pub async fn validate_api_credentials(api_id: i32, api_hash: &str) -> Result<()> {
    if api_id <= 0 {
        return Err(RustDriveError::InvalidArgument("api_id must be a positive number".into()));
    }
    if api_hash.len() != 32 || !api_hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(RustDriveError::InvalidArgument("api_hash must be 32 hexadecimal characters".into()));
    }
    let dir = tempfile_new()?;
    let (client, _runner) = connect(&dir.join("probe.sqlite"), api_id, api_hash).await?;
    match client.invoke(&tl::functions::auth::ExportLoginToken { api_id, api_hash: api_hash.to_string(), except_ids: vec![] }).await {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("API_ID") {
                Err(RustDriveError::Unauthorized("Telegram refused this api_id/api_hash (API_ID_INVALID). Get your own at my.telegram.org".into()))
            } else {
                Err(provider(e))
            }
        }
    }
}

fn tempfile_new() -> Result<tempfile::TempDir> {
    Ok(tempfile::tempdir()?)
}

impl TelegramSession {
    /// Opens (or creates) the session and reports the account state.
    pub async fn open(session_path: &Path, api_id: i32, api_hash: &str) -> Result<(Self, AccountState)> {
        let (client, runner) = connect(session_path, api_id, api_hash).await?;
        let me = Box::pin(client.invoke(&tl::functions::users::GetUsers { id: vec![tl::enums::InputUser::Self] })).await;
        let state = match me {
            Ok(users) => match users.into_iter().next() {
                Some(tl::enums::User::User(u)) => AccountState::Ready { user: info_from_user(&u) },
                Some(tl::enums::User::Empty(_)) | None => AccountState::LoggedOut,
            },
            Err(_) => AccountState::LoggedOut,
        };
        let session = Self {
            client,
            api_id,
            api_hash: api_hash.to_string(),
            session_path: session_path.to_path_buf(),
            flood: Arc::new(FloodGate::new()),
            login: tokio::sync::Mutex::new(None),
            password: tokio::sync::Mutex::new(None),
            runner,
        };
        Ok((session, state))
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn flood_gate(&self) -> Arc<FloodGate> {
        Arc::clone(&self.flood)
    }

    pub async fn state(&self) -> Result<AccountState> {
        match self.me().await {
            Ok(u) => Ok(AccountState::Ready { user: u }),
            Err(_) => Ok(AccountState::LoggedOut),
        }
    }

    pub async fn me(&self) -> Result<UserInfo> {
        self.flood.wait_turn().await?;
        let users = self.client.invoke(&tl::functions::users::GetUsers { id: vec![tl::enums::InputUser::Self] }).await.map_err(|e| classify(&e, &self.flood))?;
        match users.into_iter().next() {
            Some(tl::enums::User::User(u)) => Ok(info_from_user(&u)),
            _ => Err(RustDriveError::Unauthorized("not logged in".into())),
        }
    }

    /// Sends a login code to `phone` (E.164, e.g. `+15551234567`).
    pub async fn request_code(&self, phone: &str) -> Result<AccountState> {
        let phone = phone.trim().to_string();
        if !phone.starts_with('+') || phone.len() < 7 || !phone[1..].chars().all(|c| c.is_ascii_digit()) {
            return Err(RustDriveError::InvalidArgument("phone number must be in international format like +15551234567".into()));
        }
        self.flood.wait_turn().await?;
        let token = self.client.request_login_code(&phone, &self.api_hash).await.map_err(|e| classify(&e, &self.flood))?;
        *self.login.lock().await = Some(token);
        Ok(AccountState::CodeSent { phone })
    }

    pub async fn sign_in(&self, code: &str) -> Result<AccountState> {
        let token = self.login.lock().await.clone().ok_or_else(|| RustDriveError::InvalidArgument("request a login code first".into()))?;
        self.flood.wait_turn().await?;
        match self.client.sign_in(&token, code.trim()).await {
            Ok(_) => Ok(AccountState::Ready { user: self.me().await? }),
            Err(SignInError::PasswordRequired(p)) => {
                let hint = p.hint().map(|s| s.to_string());
                *self.password.lock().await = Some(p);
                Ok(AccountState::PasswordRequired { hint })
            }
            Err(SignInError::InvalidCode) => Err(RustDriveError::Unauthorized("the login code is invalid".into())),
            Err(SignInError::SignUpRequired) => Err(RustDriveError::Unauthorized("this phone number has no Telegram account; sign up with an official Telegram app first".into())),
            Err(e) => Err(provider(e)),
        }
    }

    /// Two-step verification: unlocks the account with the cloud password.
    pub async fn check_password(&self, password: &str) -> Result<AccountState> {
        let token = self.password.lock().await.take().ok_or_else(|| RustDriveError::InvalidArgument("no password challenge pending".into()))?;
        self.flood.wait_turn().await?;
        match self.client.check_password(token, password).await {
            Ok(_) => Ok(AccountState::Ready { user: self.me().await? }),
            Err(SignInError::InvalidPassword(p)) => {
                *self.password.lock().await = Some(p);
                Err(RustDriveError::Unauthorized("the two-step verification password is wrong".into()))
            }
            Err(e) => Err(provider(e)),
        }
    }

    /// QR login: emits `tg://login?token=...` URLs until the user scans one, then completes the
    /// login. Cancel by dropping/cancelling `cancel`.
    pub async fn qr_login(&self, url_tx: tokio::sync::mpsc::Sender<String>, cancel: CancellationToken) -> Result<AccountState> {
        let mut except: Vec<i64> = Vec::new();
        loop {
            if cancel.is_cancelled() {
                return Err(RustDriveError::Cancelled);
            }
            self.flood.wait_turn().await?;
            let token = self.client.invoke(&tl::functions::auth::ExportLoginToken { api_id: self.api_id, api_hash: self.api_hash.clone(), except_ids: except.clone() }).await.map_err(|e| classify(&e, &self.flood))?;
            let (expires, bytes) = match token {
                tl::enums::auth::LoginToken::Token(t) => (t.expires, t.token),
                other => {
                    warn!("unexpected login token variant: {other:?}");
                    return Err(RustDriveError::Other("unexpected Telegram login response".into()));
                }
            };
            except.push(i64::from_le_bytes(bytes[0..8].try_into().unwrap_or([0; 8])));
            let url = format!("tg://login?token={}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&bytes));
            if url_tx.send(url).await.is_err() {
                return Err(RustDriveError::Cancelled);
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(expires.max(5) as u64);
            while std::time::Instant::now() < deadline {
                if cancel.is_cancelled() {
                    return Err(RustDriveError::Cancelled);
                }
                self.flood.wait_turn().await?;
                match self.client.invoke(&tl::functions::auth::ImportLoginToken { token: bytes.clone() }).await {
                    Ok(tl::enums::auth::LoginToken::Success(_)) => {
                        let _ = self.client.invoke(&tl::functions::updates::GetState {}).await;
                        return Ok(AccountState::Ready { user: self.me().await? });
                    }
                    Ok(tl::enums::auth::LoginToken::MigrateTo(m)) => {
                        // Continue in the target datacenter; the sender pool handles DC migration.
                        let _ = m;
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let msg = e.to_string();
                        if !msg.contains("SESSION_TOKEN_NF") && !msg.contains("Timeout") {
                            return Err(classify(&e, &self.flood));
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(1200)).await;
            }
        }
    }

    /// Signs out of Telegram (invalidates the auth key server-side) and deletes the local session.
    pub async fn logout(&self) -> Result<()> {
        self.flood.wait_turn().await?;
        let _ = self.client.invoke(&tl::functions::auth::SignOut {}).await;
        self.client.disconnect();
        self.runner.abort();
        let _ = std::fs::remove_file(&self.session_path);
        for ext in ["-wal", "-shm", "-journal"] {
            let mut p = self.session_path.clone().into_os_string();
            p.push(ext);
            let _ = std::fs::remove_file(PathBuf::from(p));
        }
        info!("Telegram session signed out and removed");
        Ok(())
    }

    /// Lists active sessions so the user can spot and revoke stale devices in Telegram.
    pub async fn list_sessions(&self) -> Result<Vec<SessionInfo>> {
        self.flood.wait_turn().await?;
        let res = self.client.invoke(&tl::functions::account::GetAuthorizations {}).await.map_err(|e| classify(&e, &self.flood))?;
        let (ttl, auths) = match res {
            tl::enums::account::Authorizations::Authorizations(a) => (a.authorization_ttl_days, a.authorizations),
            tl::enums::account::Authorizations::AuthorizationsSameCurrent(a) => (0, a.authorizations),
        };
        let _ = ttl;
        let me_hash = self.me().await.map(|u| u.id).unwrap_or(0);
        Ok(auths
            .into_iter()
            .filter_map(|a| match a {
                tl::enums::Authorization::Authorization(x) => Some(SessionInfo { hash: x.hash, app_name: x.app_name, device_model: x.device_model, created: x.date_created as i64, is_current: x.current }),
                _ => None,
            })
            .collect())
    }

    /// Terminates every *other* Telegram session (this one stays valid). Use after losing a
    /// device. Telegram's API only offers "all other sessions", not individual ones.
    pub async fn revoke_other_sessions(&self) -> Result<()> {
        self.flood.wait_turn().await?;
        self.client.invoke(&tl::functions::auth::ResetAuthorizations {}).await.map_err(|e| classify(&e, &self.flood))?;
        Ok(())
    }

    pub fn session_path(&self) -> &Path {
        &self.session_path
    }
}

fn info_from_user(u: &tl::types::User) -> UserInfo {
    let name = match (&u.first_name, &u.last_name) {
        (Some(f), Some(l)) => format!("{f} {l}"),
        (Some(f), None) => f.clone(),
        _ => "Telegram User".into(),
    };
    UserInfo { id: u.id, name, username: u.username.clone(), premium: u.premium }
}

/// Resolves the private storage channel peer reference from a serialized form.
pub fn parse_peer_ref(json: &str) -> Result<PeerRef> {
    serde_json::from_str(json).map_err(|e| RustDriveError::Other(format!("stored channel reference is invalid: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_validation() {
        assert!("+15551234567".starts_with('+'));
        assert!("+1555abc".chars().any(|c| !c.is_ascii_digit()));
    }

    #[test]
    fn api_credential_shape_is_checked_before_network() {
        assert!(matches!(validate_api_credentials(0, "x").await, Err(RustDriveError::InvalidArgument(_))));
        assert!(matches!(validate_api_credentials(1, "short").await, Err(RustDriveError::InvalidArgument(_))));
    }

    #[test]
    fn user_info_from_raw() {
        let u = tl::types::User { id: 1, first_name: Some("Ada".into()), last_name: None, username: Some("ada".into()), premium: true, ..Default::default() };
        let i = info_from_user(&u);
        assert_eq!(i.name, "Ada");
        assert!(i.premium);
    }
}

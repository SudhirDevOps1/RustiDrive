//! # rustidrive-update-engine
//!
//! In-app, one-click, user-initiated self-update from GitHub Releases.
//!
//! * **Check** (read-only, 12 s timeout, no telemetry): `GET /repos/{owner}/{repo}/releases/latest`,
//!   skip drafts/prereleases, compare SemVer with the running version.
//! * **Guard**: the installer URL must start with `https://github.com/{owner}/{repo}/releases/download/`
//!   and end with `.exe`. Anything else is refused before a single byte is downloaded.
//! * **Download**: streamed to `%TEMP%\<App>-Setup-Update.exe.part` with a progress callback
//!   (`0.0..=1.0`), then verified (size > 1 MiB, `MZ` header) and atomically renamed to `.exe`.
//! * **Install**: the installer is launched with `/SILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS`;
//!   the caller then exits (tray icon removed first) so the installer can replace locked files.
//!
//! The module never downloads or installs without an explicit user action.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustidrive_app_core::{RustDriveError, Result, version};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const API_BASE: &str = "https://api.github.com";
pub const TIMEOUT_SECS: u64 = 12;
pub const MIN_INSTALLER_BYTES: u64 = 1024 * 1024;
pub const USER_AGENT: &str = concat!("RustiDrive/", env!("CARGO_PKG_VERSION"), " (self-update)");

/// Callback receiving download progress as a fraction `0.0..=1.0`.
pub type ProgressCallback = Arc<dyn Fn(f64) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub release_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub current_version: String,
    pub update: Option<UpdateInfo>,
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| RustDriveError::Network(e.to_string()))
}

/// Extracts `owner/repo` from an HTTPS GitHub URL.
pub fn parse_repo(url: &str) -> Option<(String, String)> {
    let rest = url.trim().trim_end_matches('/').strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim_end_matches(".git");
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

/// The download prefix every installer asset must have.
pub fn trusted_prefix(owner: &str, repo: &str) -> String {
    format!("https://github.com/{owner}/{repo}/releases/download/")
}

/// Security guard: only `https://github.com/<owner>/<repo>/releases/download/...<name>.exe`.
pub fn is_trusted_download_url(url: &str, owner: &str, repo: &str) -> bool {
    let prefix = trusted_prefix(owner, repo);
    if !url.starts_with(&prefix) {
        return false;
    }
    if url.contains('@') || url.contains("..") || url.contains('?') || url.contains('#') || url.contains('\\') || url.contains(' ') {
        return false;
    }
    let name = &url[prefix.len()..];
    if name.is_empty() || name.starts_with('/') || name.ends_with('/') {
        return false;
    }
    let file = name.rsplit('/').next().unwrap_or("");
    file.len() > 4 && file.to_ascii_lowercase().ends_with(".exe")
}

/// Picks the official Windows setup asset (`*Setup*.exe`) from a release document.
pub fn select_setup_asset(release: &Value) -> Option<(String, String, u64)> {
    let assets = release.get("assets")?.as_array()?;
    let mut best: Option<(String, String, u64)> = None;
    for a in assets {
        let name = a.get("name")?.as_str()?;
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".exe") || !lower.contains("setup") {
            continue;
        }
        let url = a.get("browser_download_url")?.as_str()?.to_string();
        let size = a.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        if lower.contains("portable") {
            continue;
        }
        best = Some((name.to_string(), url, size));
    }
    best
}

/// Fetches the latest release and compares versions. Never downloads anything.
pub async fn check_latest(owner: &str, repo: &str) -> Result<UpdateCheck> {
    let url = format!("{API_BASE}/repos/{owner}/{repo}/releases/latest");
    let client = http_client()?;
    let resp = client.get(&url).header("Accept", "application/vnd.github+json").send().await.map_err(|e| RustDriveError::Network(e.to_string()))?;
    // 404: no non-prerelease release published yet. That is "no update", not an error.
    if resp.status().as_u16() == 404 {
        return Ok(UpdateCheck { current_version: version::VERSION.to_string(), update: None });
    }
    if !resp.status().is_success() {
        return Err(RustDriveError::Network(format!("GitHub returned HTTP {}", resp.status())));
    }
    let release: Value = resp.json().await.map_err(|e| RustDriveError::Network(e.to_string()))?;
    evaluate_release(owner, repo, &release, version::VERSION)
}

/// Pure evaluation of a release document (separable for tests).
pub fn evaluate_release(owner: &str, repo: &str, release: &Value, current: &str) -> Result<UpdateCheck> {
    if release.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) || release.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Ok(UpdateCheck { current_version: current.to_string(), update: None });
    }
    let tag = release.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
    let latest = match version::parse_version(tag) {
        Some(v) => v,
        None => return Ok(UpdateCheck { current_version: current.to_string(), update: None }),
    };
    let current_v = version::parse_version(current).ok_or_else(|| RustDriveError::Other(format!("invalid running version {current}")))?;
    if latest <= current_v {
        return Ok(UpdateCheck { current_version: current.to_string(), update: None });
    }
    let (asset_name, asset_url, asset_size) = select_setup_asset(release).ok_or_else(|| RustDriveError::Other("release has no Windows Setup asset".into()))?;
    if !is_trusted_download_url(&asset_url, owner, repo) {
        return Err(RustDriveError::PermissionDenied(format!("refusing untrusted installer URL: {asset_url}")));
    }
    Ok(UpdateCheck {
        current_version: current.to_string(),
        update: Some(UpdateInfo { version: latest.to_string(), notes: release.get("body").and_then(|v| v.as_str()).unwrap_or("").chars().take(2000).collect(), asset_name, asset_url, asset_size, release_url: release.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string() }),
    })
}

/// Verifies a buffer is a plausible Windows installer: > 1 MiB and starts with `MZ`.
pub fn verify_installer_bytes(head: &[u8], total_len: u64) -> Result<()> {
    if total_len < MIN_INSTALLER_BYTES {
        return Err(RustDriveError::Integrity(format!("downloaded file is only {total_len} bytes")));
    }
    if head.len() < 2 || &head[..2] != b"MZ" {
        return Err(RustDriveError::Integrity("downloaded file is not a Windows executable (missing MZ header)".into()));
    }
    Ok(())
}

/// Streams the installer to `part_path`, verifying and atomically renaming to `final_path`.
pub async fn download_installer(
    url: &str,
    owner: &str,
    repo: &str,
    part_path: &Path,
    final_path: &Path,
    progress: Option<ProgressCallback>,
) -> Result<PathBuf> {
    if !is_trusted_download_url(url, owner, repo) {
        return Err(RustDriveError::PermissionDenied(format!("refusing untrusted installer URL: {url}")));
    }
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
    };
    let client = http_client()?;
    let resp = client.get(url).send().await.map_err(|e| RustDriveError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(RustDriveError::Network(format!("download returned HTTP {}", resp.status())));
    }
    let total = resp.content_length();
    use futures::StreamExt;
    let mut stream = resp.bytes_stream();
    let file = std::fs::File::create(part_path).map_err(|e| RustDriveError::Io(e.to_string()))?;
    let mut writer = std::io::BufWriter::new(file);
    let mut received: u64 = 0;
    let mut head: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            cleanup(part_path);
            RustDriveError::Network(e.to_string())
        })?;
        if head.len() < 2 {
            let take = (2 - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..take]);
        }
        std::io::Write::write_all(&mut writer, &chunk).map_err(|e| {
            cleanup(part_path);
            RustDriveError::Io(e.to_string())
        })?;
        received += chunk.len() as u64;
        if let Some(cb) = &progress {
            let fraction = total.map(|t| received as f64 / t as f64).unwrap_or(0.0).min(1.0);
            cb(fraction);
        }
    }
    std::io::Write::flush(&mut writer).map_err(|e| RustDriveError::Io(e.to_string()))?;
    drop(writer);
    if let Err(e) = verify_installer_bytes(&head, received) {
        cleanup(part_path);
        return Err(e);
    }
    if let Some(t) = total {
        if t != received {
            cleanup(part_path);
            return Err(RustDriveError::Integrity(format!("download incomplete: {received} of {t} bytes")));
        }
    }
    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(part_path, final_path).map_err(|e| {
        cleanup(part_path);
        RustDriveError::Io(format!("could not finalise installer: {e}"))
    })?;
    if let Some(cb) = &progress {
        cb(1.0);
    }
    Ok(final_path.to_path_buf())
}

/// Launches the installer silently and returns immediately. Windows only.
pub fn launch_installer(installer: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new(installer)
            .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
            .spawn()
            .map_err(|e| RustDriveError::Io(format!("could not start installer: {e}")))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = installer;
        Err(RustDriveError::Unsupported("in-app updates are supported on Windows only; use your package manager".into()))
    }
}

/// Default installer paths under the user's temp directory.
pub fn installer_paths(app_name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir();
    (base.join(format!("{app_name}-Setup-Update.exe.part")), base.join(format!("{app_name}-Setup-Update.exe")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(asset_url: &str, prerelease: bool) -> Value {
        json!({
            "tag_name": "v1.2.0",
            "prerelease": prerelease,
            "draft": false,
            "body": "notes",
            "html_url": "https://github.com/o/r/releases/tag/v1.2.0",
            "assets": [
                {"name": "RustiDrive-1.2.0-portable.exe", "browser_download_url": "https://github.com/o/r/releases/download/v1.2.0/RustiDrive-1.2.0-portable.exe", "size": 5},
                {"name": "RustiDrive-Setup-1.2.0-x64.exe", "browser_download_url": asset_url, "size": 7}
            ]
        })
    }

    #[test]
    fn trusted_url_rules() {
        let ok = "https://github.com/o/r/releases/download/v1.2.0/RustiDrive-Setup-1.2.0-x64.exe";
        assert!(is_trusted_download_url(ok, "o", "r"));
        assert!(!is_trusted_download_url("http://github.com/o/r/releases/download/v1/x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/other/releases/download/v1/x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://evil.example/o/r/releases/download/v1/x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/r/releases/download/v1/x.zip", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/r/releases/download/../x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://user@github.com/o/r/releases/download/v1/x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/r/releases/download/v1/x.exe?x=1", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/r/releases/other/v1/x.exe", "o", "r"));
        assert!(!is_trusted_download_url("https://github.com/o/r/releases/download/", "o", "r"));
    }

    #[test]
    fn selects_setup_not_portable() {
        let r = release("https://github.com/o/r/releases/download/v1.2.0/RustiDrive-Setup-1.2.0-x64.exe", false);
        let (name, _, size) = select_setup_asset(&r).unwrap();
        assert_eq!(name, "RustiDrive-Setup-1.2.0-x64.exe");
        assert_eq!(size, 7);
    }

    #[test]
    fn newer_release_is_offered_and_older_is_not() {
        let r = release("https://github.com/o/r/releases/download/v1.2.0/RustiDrive-Setup-1.2.0-x64.exe", false);
        let c = evaluate_release("o", "r", &r, "1.0.0").unwrap();
        assert_eq!(c.update.unwrap().version, "1.2.0");
        assert!(evaluate_release("o", "r", &r, "1.2.0").unwrap().update.is_none());
        assert!(evaluate_release("o", "r", &r, "2.0.0").unwrap().update.is_none());
    }

    #[test]
    fn prerelease_and_untrusted_asset_are_rejected() {
        let r = release("https://github.com/o/r/releases/download/v1.2.0/RustiDrive-Setup-1.2.0-x64.exe", true);
        assert!(evaluate_release("o", "r", &r, "1.0.0").unwrap().update.is_none());
        let r = release("https://evil.example/x.exe", false);
        assert!(matches!(evaluate_release("o", "r", &r, "1.0.0"), Err(RustDriveError::PermissionDenied(_))));
    }

    #[test]
    fn pe_header_and_size_checks() {
        assert!(verify_installer_bytes(b"MZ", 2_000_000).is_ok());
        assert!(verify_installer_bytes(b"MZ", 100).is_err());
        assert!(verify_installer_bytes(b"PK", 2_000_000).is_err());
        assert!(verify_installer_bytes(b"", 2_000_000).is_err());
    }

    #[test]
    fn repo_parse() {
        assert_eq!(parse_repo("https://github.com/SudhirDevOps1/RustiDrive.git"), Some(("SudhirDevOps1".into(), "RustiDrive".into())));
        assert_eq!(parse_repo("https://github.com/SudhirDevOps1/RustiDrive/"), Some(("SudhirDevOps1".into(), "RustiDrive".into())));
        assert!(parse_repo("https://gitlab.com/x/y").is_none());
    }

    #[tokio::test]
    async fn download_refuses_untrusted_url_without_network() {
        let (part, final_) = installer_paths("T");
        let err = download_installer("https://evil.example/a.exe", "o", "r", &part, &final_, None).await.unwrap_err();
        assert!(matches!(err, RustDriveError::PermissionDenied(_)));
        let _ = std::fs::remove_file(&part);
    }
}

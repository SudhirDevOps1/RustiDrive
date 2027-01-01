//! # rustidrive-diagnostics
//!
//! Builds a diagnostic report the user can export and share. Every string passes through
//! `redact` so phone numbers, API hashes, tokens and long hex blobs never leave the machine.

use std::sync::Arc;

use rustidrive_app_core::redact;
use rustidrive_metadata_store::MetadataRepository;
use rustidrive_storage_engine::ObjectStore;
use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub generated_at: String,
    pub checks: Vec<Check>,
    pub log_tail: Vec<String>,
    pub note: String,
}

/// Reads the last `n` lines of the newest log file, redacted.
pub async fn log_tail(log_dir: &std::path::Path, n: usize) -> Vec<String> {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(log_dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            let p = e.path();
            if p.extension().map(|x| x == "log").unwrap_or(false) {
                files.push(p);
            }
        }
    }
    files.sort();
    let Some(last) = files.pop() else { return Vec::new() };
    match tokio::fs::read_to_string(&last).await {
        Ok(s) => s.lines().rev().take(n).map(|l| redact::redact(l).chars().take(400).collect()).collect::<Vec<_>>().into_iter().rev().collect(),
        Err(_) => Vec::new(),
    }
}

/// Runs all checks and assembles the report.
pub async fn build_report(
    repo: &Arc<dyn MetadataRepository>,
    store: &Arc<ObjectStore>,
    log_dir: &std::path::Path,
    mount_status: Option<Result<String, String>>,
) -> DiagnosticReport {
    let mut checks = Vec::new();
    let integrity = repo.integrity_check().await;
    checks.push(match &integrity {
        Ok(v) if v.is_empty() => Check { name: "metadata-integrity".into(), ok: true, detail: "SQLite integrity_check ok; no orphans, duplicates or missing manifests".into() },
        Ok(v) => Check { name: "metadata-integrity".into(), ok: false, detail: redact::redact(&v.join("; ")) },
        Err(e) => Check { name: "metadata-integrity".into(), ok: false, detail: redact::redact(&e.to_string()) },
    });
    let stats = repo.stats().await.unwrap_or_default();
    checks.push(Check { name: "index-stats".into(), ok: true, detail: format!("{} files, {} folders, {} bytes, {} pending, {} conflicts", stats.files, stats.folders, stats.bytes, stats.pending, stats.conflicts) });
    checks.push(match store.provider().health().await {
        Ok(h) => Check { name: "provider-health".into(), ok: h.ok, detail: redact::redact(&format!("{} ({:?} ms)", h.detail, h.latency_ms)) },
        Err(e) => Check { name: "provider-health".into(), ok: false, detail: redact::redact(&e.to_string()) },
    });
    checks.push(match store.provider().capabilities().await {
        Ok(c) => Check { name: "provider-limits".into(), ok: true, detail: redact::redact(&c.note) },
        Err(e) => Check { name: "provider-limits".into(), ok: false, detail: redact::redact(&e.to_string()) },
    });
    checks.push(match mount_status {
        Some(Ok(m)) => Check { name: "virtual-drive".into(), ok: true, detail: redact::redact(&m) },
        Some(Err(e)) => Check { name: "virtual-drive".into(), ok: false, detail: redact::redact(&e) },
        None => Check { name: "virtual-drive".into(), ok: false, detail: "not mounted".into() },
    });
    let unsynced = repo.unsynced_changes().await.map(|c| c.len()).unwrap_or(0);
    checks.push(Check { name: "offline-queue".into(), ok: true, detail: format!("{unsynced} change(s) awaiting upload") });
    checks.push(Check { name: "telemetry".into(), ok: true, detail: "none: RustiDrive never sends analytics; this report is only written when you export it".into() });
    let log_tail = log_tail(log_dir, 200).await;
    if log_tail.iter().any(|l| l.contains("ERROR")) {
        warn!("diagnostics: log tail contains errors");
    }
    DiagnosticReport {
        app_version: rustidrive_app_core::version::VERSION.into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        checks,
        log_tail,
        note: "Secrets are redacted. Review before sharing: file names may be personal.".into(),
    }
}

/// Renders the report as readable text.
pub fn render_text(r: &DiagnosticReport) -> String {
    let mut s = format!("RustiDrive diagnostics {} — {} {}\nGenerated {}\n\n", r.app_version, r.os, r.arch, r.generated_at);
    for c in &r.checks {
        s.push_str(&format!("[{}] {}: {}\n", if c.ok { "ok" } else { "FAIL" }, c.name, c.detail));
    }
    s.push_str("\n--- recent log lines (redacted) ---\n");
    for l in &r.log_tail {
        s.push_str(l);
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidrive_metadata_store::SqliteRepository;
    use rustidrive_storage_engine::memory::MemoryProvider;

    #[tokio::test]
    async fn report_redacts_and_renders() {
        let dir = tempfile::tempdir().unwrap();
        let repo: Arc<dyn MetadataRepository> = Arc::new(SqliteRepository::open(&dir.path().join("m.db")).unwrap());
        let store = Arc::new(ObjectStore::new(Arc::new(MemoryProvider::new())));
        tokio::fs::write(dir.path().join("rustidrive-2026-01-01.log"), "INFO phone +919876543210 logged in\n").await.unwrap();
        let r = build_report(&repo, &store, dir.path(), Some(Err("mount failed api_hash=0123456789abcdef0123456789abcdef".into()))).await;
        let text = render_text(&r);
        assert!(!text.contains("9876543210"));
        assert!(!text.contains("0123456789abcdef"));
        assert!(text.contains("[FAIL] virtual-drive"));
        assert!(r.checks.iter().any(|c| c.name == "telemetry"));
    }
}

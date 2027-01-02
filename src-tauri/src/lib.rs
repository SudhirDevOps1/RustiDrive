//! RustiDrive desktop shell. The Tauri layer only wires the Rust engines to the UI:
//! commands (`commands`), tray (`tray`), startup/shutdown, background timers and events.

pub mod commands;
pub mod mount;
pub mod shutdown;
pub mod state;
pub mod tray;

pub const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

use std::sync::Arc;

use rustidrive_app_core::config::AppSettings;
use tauri::{Emitter, Manager, State};

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let _guard = runtime.enter();
    let rt_handle = runtime.handle().clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::account_status,
            commands::account_set_api_id,
            commands::account_request_code,
            commands::account_sign_in,
            commands::account_check_password,
            commands::account_qr_start,
            commands::account_qr_stop,
            commands::account_logout,
            commands::account_sessions,
            commands::account_revoke_other_sessions,
            commands::vault_status,
            commands::vault_create,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_change_password,
            commands::drive_list,
            commands::drive_stat,
            commands::drive_mkdir,
            commands::drive_rename,
            commands::drive_move,
            commands::drive_copy,
            commands::drive_delete,
            commands::drive_restore,
            commands::drive_favorite,
            commands::drive_pin_offline,
            commands::drive_search,
            commands::drive_recent,
            commands::drive_favorites,
            commands::drive_offline,
            commands::drive_conflicts,
            commands::drive_resolve_conflict,
            commands::drive_check_checksum,
            commands::drive_duplicates,
            commands::storage_overview,
            commands::transfers_list,
            commands::transfer_upload,
            commands::transfer_download,
            commands::transfer_pause,
            commands::transfer_resume,
            commands::transfer_cancel,
            commands::transfer_retry,
            commands::transfer_set_priority,
            commands::transfers_clear_finished,
            commands::transfers_speed_history,
            commands::cache_stats,
            commands::cache_clear,
            commands::cache_verify,
            commands::cache_set_limit,
            commands::sync_status,
            commands::sync_now,
            commands::sync_rebuild_index,
            commands::devices_remove,
            commands::mount_status,
            commands::mount_drive,
            commands::unmount_drive,
            commands::settings_get,
            commands::settings_set,
            commands::autostart_set,
            commands::settings_export,
            commands::settings_import,
            commands::diag_report,
            commands::app_info,
            commands::update_check,
            commands::update_install,
            commands::mount_health,
            commands::preview_thumbnail,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let state = rt_handle.block_on(AppState::bootstrap())?;
            let settings = state.settings.read().expect("settings").clone();
            let min = rustidrive_platform::cli::wants_minimized() || settings.start_minimized;
            app.manage(state);
            rt_handle.spawn(background_tasks(handle.clone()));
            tray::build(app.handle())?;
            if let Some(w) = app.get_webview_window("main") {
                if min && settings.close_to_tray {
                    let _ = w.hide();
                } else {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            if settings.auto_mount {
                let h = handle.clone();
                rt_handle.spawn(async move {
                    let _ = tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    let s = h.state::<AppState>();
                    let store = s.store.read().expect("store").clone();
                    let cache = s.cache.read().expect("cache").clone();
                    let settings = s.settings.read().expect("settings").clone();
                    let backend = Arc::new(rustidrive_filesystem::backend::DriveBackend::new(s.repo.clone(), store, s.transfers.clone(), cache, state::key_source(&s.key), s.device.id.clone()));
                    match mount::mount_backend(backend, &settings).await {
                        Ok(fs) => {
                            *s.mount.lock().expect("mount") = Some(fs);
                        }
                        Err(e) => {
                            *s.mount_error.write().expect("mount error") = Some(rustidrive_app_core::redact::redact(&e.to_string()));
                        }
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let s = window.state::<AppState>();
                if s.settings.read().expect("settings").close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building RustiDrive")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                shutdown::graceful(app);
            }
        });
}

/// Periodic work: forward transfer updates to the UI, auto-lock, auto-sync.
async fn background_tasks(app: tauri::AppHandle) {
    let s: State<'_, AppState> = app.state();
    let mut updates = s.transfers.subscribe();
    let repo = s.repo.clone();
    loop {
        tokio::select! {
            ev = updates.recv() => {
                if let Ok(ev) = ev {
                    match ev {
                        rustidrive_transfer_engine::TransferEvent::Updated(list) => {
                            let list = merge_progress(&s, list);
                            let _ = app.emit("transfers://update", list);
                        }
                    }
                }
            }
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {
                auto_lock(&app).await;
                auto_sync(&app, &repo).await;
            }
        }
    }
}

fn merge_progress(s: &AppState, mut list: Vec<rustidrive_metadata_store::TransferRecord>) -> Vec<rustidrive_metadata_store::TransferRecord> {
    let _ = s;
    list.retain(|t| t.state != rustidrive_metadata_store::TransferState::Done || t.finished_at.map(|f| chrono::Utc::now().timestamp_millis() - f < 60_000).unwrap_or(true));
    list
}

async fn auto_lock(app: &tauri::AppHandle) {
    let s: State<'_, AppState> = app.state();
    let secs = s.settings.read().expect("settings").auto_lock_secs;
    if let Some(secs) = secs.filter(|v| *v > 0) {
        let unlocked_at: i64 = s.repo.kv_get("vault_unlocked_at").await.ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
        if unlocked_at > 0 && chrono::Utc::now().timestamp_millis() - unlocked_at > secs as i64 * 1000 {
            *s.key.lock().expect("key slot") = None;
            let _ = s.repo.kv_set("vault_unlocked_at", "0").await;
            let _ = app.emit("vault://status", "locked");
        }
    }
}

async fn auto_sync(app: &tauri::AppHandle, repo: &Arc<dyn rustidrive_metadata_store::MetadataRepository>) {
    let s: State<'_, AppState> = app.state();
    let (auto, interval) = {
        let st = s.settings.read().expect("settings");
        (st.auto_sync, st.sync_interval_secs)
    };
    if !auto || *s.provider_kind.read().expect("kind") == "local" {
        return;
    }
    // A locked vault must not publish the index with plaintext names.
    if s.vault.read().map(|v| v.is_some()).unwrap_or(false) && !s.is_unlocked() {
        return;
    }
    let last = s.last_sync.read().expect("sync").unwrap_or(0);
    if chrono::Utc::now().timestamp_millis() - last < interval as i64 * 1000 {
        return;
    }
    let engine = rustidrive_sync_engine::SyncEngine::new(repo.clone(), s.store.read().expect("store").clone(), state::key_source(&s.key), rustidrive_metadata_store::Device { id: s.device.id.clone(), name: s.device.name.clone(), os: rustidrive_app_core::device::os_name(), created_at: 0, last_seen: chrono::Utc::now().timestamp_millis(), removed: false, session_hint: "RustiDrive".into() });
    if let Ok(r) = engine.run().await {
        *s.last_sync.write().expect("sync") = Some(r.finished_at);
        *s.sync_revision.write().expect("rev") = Some(r.revision);
        let _ = app.emit("sync://status", "done");
    }
}

/// Settings helper kept public for the tray module.
pub fn settings_of(app: &tauri::AppHandle) -> AppSettings {
    app.state::<AppState>().settings.read().expect("settings").clone()
}

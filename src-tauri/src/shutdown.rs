//! Graceful shutdown: stop background work, unmount, drop the tray icon, then exit.

use tauri::{AppHandle, Manager};

pub fn graceful(app: &AppHandle) {
    if let Some(s) = app.try_state::<crate::state::AppState>() {
        s.transfers.stop();
        if let Ok(mut m) = s.mount.lock() {
            if let Some(fs) = m.take() {
                let _ = fs.unmount();
            }
        }
    }
    // Remove the tray icon first so the shell never shows a ghost icon while files unlock.
    app.remove_tray_by_id("main");
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.close();
    }
    app.exit(0);
}

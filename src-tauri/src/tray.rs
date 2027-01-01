//! System tray: show/hide, quick actions and a clean quit.

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};

use crate::shutdown;

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Open RustiDrive", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", "Sync now", true, None::<&str>)?;
    let lock = MenuItem::with_id(app, "lock", "Lock vault", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit RustiDrive", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &sync, &lock, &quit])?;
    let icon = app.default_window_icon().cloned().expect("window icon");
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("RustiDrive — private cloud drive")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => reveal(app),
            "quit" => shutdown::graceful(app),
            "sync" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let s = app.state::<crate::state::AppState>();
                    if let Ok(engine) = crate::commands::build_sync_pub(&s) {
                        if let Ok(r) = engine.run().await {
                            *s.last_sync.write().expect("sync") = Some(r.finished_at);
                            let _ = app.emit("sync://status", "done");
                        }
                    }
                });
            }
            "lock" => {
                let s = app.state::<crate::state::AppState>();
                *s.key.lock().expect("key slot") = None;
                let _ = app.emit("vault://status", "locked");
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                reveal(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn reveal(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

//! User-level autostart management. Never requires administrator rights.
//!
//! | Platform | Mechanism | Scope |
//! |---|---|---|
//! | Windows | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `<app>` | current user |
//! | macOS | `~/Library/LaunchAgents/<bundle>.plist` (`RunAtLoad`, `--minimized`) | current user |
//! | Linux | `~/.config/autostart/<app>.desktop` (`X-GNOME-Autostart-enabled`) | current user |

use rustidrive_app_core::Result;

pub const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Whether autostart is currently enabled for `app_name`.
pub fn is_enabled(app_name: &str, bundle_id: &str) -> Result<bool> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::KEY_ALL_ACCESS;
        use winreg::RegKey;
        let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let key = hkcu.open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS);
        Ok(match key {
            Ok(k) => k.get_value::<String, _>(app_name).is_ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        })
    }
    #[cfg(target_os = "macos")]
    {
        Ok(launch_agent_path(bundle_id).exists())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(autostart_desktop_path(app_name).exists())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (app_name, bundle_id);
        Ok(false)
    }
}

/// Enables or disables start-at-login. On Windows the value data is `"<exe>" --minimized`
/// (or `"<exe>"`), written under HKCU only.
pub fn set_enabled(app_name: &str, bundle_id: &str, minimized: bool, enabled: bool) -> Result<()> {
    if !enabled {
        return disable(app_name, bundle_id);
    }
    let exe = crate::current_exe()?;
    let quoted = format!("\"{}\"", exe.display());
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{KEY_ALL_ACCESS, HKEY_CURRENT_USER};
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _disp) = hkcu.create_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)?;
        let data = if minimized { format!("{quoted} --minimized") } else { quoted };
        key.set_value(app_name, &data)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let data = if minimized { format!("{quoted} --minimized") } else { quoted };
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{bundle_id}</string>\n  <key>ProgramArguments</key>\n  <array>\n{}  </array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
            if minimized { format!("    <string>{}</string>\n    <string>--minimized</string>\n", exe.display()) } else { format!("    <string>{}</string>\n", exe.display()) }
        );
        let _ = data;
        let p = launch_agent_path(bundle_id);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        rustidrive_app_core::paths::atomic_write(&p, plist.as_bytes())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={}{}\nX-GNOME-Autostart-enabled=true\nStartupNotify=false\n",
            app_name,
            quoted,
            if minimized { " --minimized" } else { "" }
        );
        let p = autostart_desktop_path(app_name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        rustidrive_app_core::paths::atomic_write(&p, desktop.as_bytes())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (app_name, bundle_id, minimized, quoted);
        Err(rustidrive_app_core::RustDriveError::Unsupported("autostart is not supported on this platform".into()))
    }
}

fn disable(app_name: &str, bundle_id: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::KEY_ALL_ACCESS;
        use winreg::RegKey;
        let hkcu = RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        match hkcu.open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS) {
            Ok(k) => match k.delete_value(app_name) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.into()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let p = launch_agent_path(bundle_id);
        match std::fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let p = autostart_desktop_path(app_name);
        match std::fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (app_name, bundle_id);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn launch_agent_path(bundle_id: &str) -> std::path::PathBuf {
    dirs_home().join("Library").join("LaunchAgents").join(format!("{bundle_id}.plist"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_desktop_path(app_name: &str) -> std::path::PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| dirs_home().join(".config"));
    base.join("autostart").join(format!("{}.desktop", app_name.to_lowercase()))
}

fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("/tmp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, unix))]
    #[test]
    fn toggle_roundtrip() {
        let app = format!("RustiDriveTest{}", std::process::id());
        let bundle = format!("dev.rustidrive.test{}", std::process::id());
        assert!(!is_enabled(&app, &bundle).unwrap());
        set_enabled(&app, &bundle, true, true).unwrap();
        assert!(is_enabled(&app, &bundle).unwrap());
        set_enabled(&app, &bundle, true, false).unwrap();
        assert!(!is_enabled(&app, &bundle).unwrap());
        // Disabling twice is fine.
        set_enabled(&app, &bundle, true, false).unwrap();
    }
}

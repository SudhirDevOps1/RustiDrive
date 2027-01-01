//! # rustidrive-platform
//!
//! Small, honest platform integrations:
//!
//! * [`autostart`] — "Start with Windows/macOS/Linux" using **user-level** mechanisms only
//!   (Windows: `HKCU\...\Run`, macOS: a LaunchAgent plist, Linux: an XDG autostart `.desktop`).
//! * [`cli`] — `--minimized` startup flag.
//! * [`power`] — battery state where the OS exposes it.
//! * [`open`] — reveal a path in the file manager.
//!
//! Lock-on-sleep detection is **not** implemented: no supported Rust API gives a reliable
//! pre-sleep notification on all three platforms, so the app relies on its auto-lock timer.

pub mod autostart;
pub mod cli;
pub mod open;
pub mod power;

/// Current executable path, used for autostart entries.
pub fn current_exe() -> rustidrive_app_core::Result<std::path::PathBuf> {
    std::env::current_exe().map_err(|e| rustidrive_app_core::RustDriveError::Io(format!("cannot locate the running executable: {e}")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn exe_exists() {
        assert!(super::current_exe().unwrap().exists());
    }
}

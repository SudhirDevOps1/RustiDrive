// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if rustidrive_platform::cli::wants_version() {
        println!("RustiDrive {}", rustidrive_app_core::version::VERSION);
        return;
    }
    rustidrive_lib::run()
}

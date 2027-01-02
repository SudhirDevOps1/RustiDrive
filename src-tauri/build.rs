fn main() {
    tauri_build::build();

    // WinFsp is delay-loaded so RustiDrive starts, shows its UI and the file manager even when
    // WinFsp is not installed; only mounting the drive letter needs it. The `winfsp` crate's
    // build helper only emits these flags for its own crate, and `cargo:rustc-link-arg` is not
    // carried from a library's build script into the binaries that link it, so the flags are
    // emitted again here for the final artifacts. `scripts/check-imports.py` verifies the result.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        let dll = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default().as_str() {
            "aarch64" => "winfsp-a64.dll",
            _ => "winfsp-x64.dll",
        };
        println!("cargo:rustc-link-lib=dylib=delayimp");
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}");
    }
}

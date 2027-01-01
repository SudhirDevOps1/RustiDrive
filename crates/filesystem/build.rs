fn main() {
    // WinFSP is delay-loaded so the app starts even when WinFsp is not installed
    // (the mount simply reports "WinFsp missing" instead of crashing).
    #[cfg(windows)]
    winfsp::build::winfsp_link_delayload();
}

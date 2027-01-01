//! Command-line flags. `--minimized` starts hidden in the tray (used by autostart).

/// True when `--minimized` (or `-m`) is present in the process arguments.
pub fn wants_minimized() -> bool {
    std::env::args().any(|a| a == "--minimized" || a == "-m")
}

/// True when `--version` was requested; the caller prints the version and exits.
pub fn wants_version() -> bool {
    std::env::args().any(|a| a == "--version" || a == "-V")
}

#[cfg(test)]
mod tests {
    #[test]
    fn flags() {
        assert!(!super::wants_minimized());
        assert!(!super::wants_version());
    }
}

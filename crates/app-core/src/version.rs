//! Compile-time version and SemVer helpers.
//!
//! The version string is defined once in the workspace `Cargo.toml` and reaches the UI,
//! the Tauri manifest and the installer through build-time checks (`scripts/check-version.mjs`).

use semver::Version;

/// Application version from `CARGO_PKG_VERSION` of the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parses a version tag such as `v1.2.3` or `1.2.3-rc.1` into a SemVer value.
/// Returns `None` when the string is not a valid version (never silently treats junk as "equal").
pub fn parse_version(input: &str) -> Option<Version> {
    let trimmed = input.trim();
    let stripped = trimmed.strip_prefix('v').or_else(|| trimmed.strip_prefix('V')).unwrap_or(trimmed);
    Version::parse(stripped).ok()
}

/// Compares two version strings. Returns `None` if either is unparseable.
/// `-1` when `a < b`, `0` when equal (build metadata ignored), `1` when `a > b`.
pub fn compare(a: &str, b: &str) -> Option<i32> {
    let mut a = parse_version(a)?;
    let mut b = parse_version(b)?;
    // Build metadata never decides precedence (`1.0.0+build.5` == `1.0.0`).
    a.build = semver::BuildMetadata::EMPTY;
    b.build = semver::BuildMetadata::EMPTY;
    Some(if a < b { -1 } else if a > b { 1 } else { 0 })
}

/// True when `candidate` is strictly newer than `current`. Prerelease candidates never
/// count as an update for a stable current version (mirrors GitHub's "latest release" semantics).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(mut c), Some(cur)) => {
            c.build = semver::BuildMetadata::EMPTY;
            c > cur && !(c.pre.as_str() != "" && cur.pre.as_str() == "")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tags_with_and_without_v() {
        assert_eq!(parse_version("v1.2.3").unwrap().to_string(), "1.2.3");
        assert_eq!(parse_version("1.10.0").unwrap().major, 1);
        assert!(parse_version("not-a-version").is_none());
    }

    #[test]
    fn compares_numerically_not_lexically() {
        assert_eq!(compare("v1.9.0", "v1.10.0"), Some(-1));
        assert_eq!(compare("1.0.10", "1.0.9"), Some(1));
        assert_eq!(compare("1.0.0+build.5", "1.0.0"), Some(0));
        assert_eq!(compare("garbage", "1.0.0"), None);
    }

    #[test]
    fn is_newer_ignores_prereleases_for_stable() {
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v1.1.0-beta.1", "1.0.0"));
        assert!(is_newer("v1.1.0-beta.2", "1.1.0-beta.1"));
    }
}

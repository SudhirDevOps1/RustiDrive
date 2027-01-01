//! Canonical error type for RustiDrive.
//!
//! Every crate converts its own errors into [`RustDriveError`] at the boundary so the
//! Tauri layer and the filesystem layer can pattern-match on *kinds* instead of strings.

use thiserror::Error;

/// Result alias used across the workspace.
pub type Result<T, E = RustDriveError> = std::result::Result<T, E>;

/// Boxed result alias for the presentation layer.
pub type BoxResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Error kinds surfaced by the storage engine. They map onto POSIX errno values in the
/// virtual filesystem layer so that operating systems show familiar messages.
#[derive(Debug, Error)]
pub enum RustDriveError {
    #[error("not found: {0}")]
    NotFound(String),

    #[error("already exists: {0}")]
    AlreadyExists(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("the vault is locked")]
    VaultLocked,

    #[error("authentication failed: {0}")]
    Unauthorized(String),

    #[error("crypto failure: {0}")]
    Crypto(String),

    #[error("integrity check failed: {0}")]
    Integrity(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("storage provider error: {0}")]
    Provider(String),

    #[error("rate limited by the storage provider; retry after {0} seconds")]
    FloodWait(u64),

    #[error("operation timed out: {0}")]
    Timeout(String),

    #[error("operation was cancelled")]
    Cancelled,

    #[error("offline")]
    Offline,

    #[error("unsupported on this platform: {0}")]
    Unsupported(String),

    #[error("mount error: {0}")]
    Mount(String),

    #[error("database error: {0}")]
    Database(String),

    #[error("io error: {0}")]
    Io(String),

    #[error("{0}")]
    Other(String),
}

impl RustDriveError {
    /// Maps the error onto a libc errno code used by the FUSE / WinFSP layers.
    /// The values are the same on Linux and macOS; WinFSP converts them via its own table.
    pub fn errno(&self) -> i32 {
        match self {
            RustDriveError::NotFound(_) => libc_errno("ENOENT"),
            RustDriveError::AlreadyExists(_) => libc_errno("EEXIST"),
            RustDriveError::InvalidArgument(_) => libc_errno("EINVAL"),
            RustDriveError::PermissionDenied(_) | RustDriveError::VaultLocked | RustDriveError::Unauthorized(_) => {
                libc_errno("EACCES")
            }
            RustDriveError::Conflict(_) => libc_errno("EEXIST"),
            RustDriveError::Offline | RustDriveError::Network(_) | RustDriveError::Timeout(_) => libc_errno("EHOSTDOWN"),
            RustDriveError::Cancelled => libc_errno("ECANCELED"),
            RustDriveError::Integrity(_) | RustDriveError::Crypto(_) => libc_errno("EIO"),
            _ => libc_errno("EIO", 5),
        }
    }

    /// Returns a stable machine readable kind used by the frontend to pick icons/copy.
    pub fn kind(&self) -> &'static str {
        match self {
            RustDriveError::NotFound(_) => "not_found",
            RustDriveError::AlreadyExists(_) => "already_exists",
            RustDriveError::InvalidArgument(_) => "invalid_argument",
            RustDriveError::PermissionDenied(_) => "permission_denied",
            RustDriveError::Conflict(_) => "conflict",
            RustDriveError::VaultLocked => "vault_locked",
            RustDriveError::Unauthorized(_) => "unauthorized",
            RustDriveError::Crypto(_) => "crypto",
            RustDriveError::Integrity(_) => "integrity",
            RustDriveError::Network(_) => "network",
            RustDriveError::Provider(_) => "provider",
            RustDriveError::FloodWait(_) => "flood_wait",
            RustDriveError::Timeout(_) => "timeout",
            RustDriveError::Cancelled => "cancelled",
            RustDriveError::Offline => "offline",
            RustDriveError::Unsupported(_) => "unsupported",
            RustDriveError::Mount(_) => "mount",
            RustDriveError::Database(_) => "database",
            RustDriveError::Io(_) => "io",
            RustDriveError::Other(_) => "other",
        }
    }
}

fn libc_errno(name: &str) -> i32 {
    #[cfg(unix)]
    {
        // Linux and macOS share the numeric values for every name used above.
        match name {
            "ENOENT" => libc::ENOENT,
            "EEXIST" => libc::EEXIST,
            "EINVAL" => libc::EINVAL,
            "EACCES" => libc::EACCES,
            "EHOSTDOWN" => libc::EHOSTDOWN,
            "ECANCELED" => libc::ECANCELED,
            _ => libc::EIO,
        }
    }
    #[cfg(not(unix))]
    {
        // WinFSP maps POSIX errno values through its own table; use the Linux numbers.
        match name {
            "ENOENT" => 2,
            "EEXIST" => 17,
            "EACCES" => 13,
            "EHOSTDOWN" => 112,
            "ECANCELED" => 125,
            "EINVAL" => 22,
            _ => 5,
        }
    }
}

impl From<std::io::Error> for RustDriveError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => RustDriveError::NotFound(e.to_string()),
            std::io::ErrorKind::PermissionDenied => RustDriveError::PermissionDenied(e.to_string()),
            std::io::ErrorKind::AlreadyExists => RustDriveError::AlreadyExists(e.to_string()),
            std::io::ErrorKind::InvalidInput => RustDriveError::InvalidArgument(e.to_string()),
            std::io::ErrorKind::TimedOut => RustDriveError::Timeout(e.to_string()),
            _ => RustDriveError::Io(e.to_string()),
        }
    }
}

impl From<rusqlite::Error> for RustDriveError {
    fn from(e: rusqlite::Error) -> Self {
        RustDriveError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for RustDriveError {
    fn from(e: serde_json::Error) -> Self {
        RustDriveError::Other(format!("serialization error: {e}"))
    }
}

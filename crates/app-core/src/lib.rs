//! # rustidrive-app-core
//!
//! Shared foundation used by every other RustiDrive crate:
//!
//! * [`error`] — the canonical error type (`RustDriveError`) and a boxed alias.
//! * [`paths`] — well-known application directories (config, cache, data, logs).
//! * [`config`] — strongly typed application settings with atomic persistence.
//! * [`redact`] — secret scrubbing used by the logger and diagnostics exporter.
//! * [`logging`] — tracing initialisation with rotation.
//! * [`version`] — compile-time version and SemVer helpers.
//! * [`device`] — stable per-installation device identity.
//!
//! This crate deliberately depends on nothing else in the workspace.

pub mod config;
pub mod device;
pub mod error;
pub mod logging;
pub mod paths;
pub mod redact;
pub mod version;

pub use error::{BoxResult, RustDriveError, Result};

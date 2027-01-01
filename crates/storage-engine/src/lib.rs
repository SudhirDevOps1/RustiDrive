//! # rustidrive-storage-engine
//!
//! Provider-agnostic object storage. Telegram is one implementation of [`StorageProvider`];
//! the in-memory and local-directory providers exist for tests and as real alternative backends.
//!
//! An *object* is a file stored in the cloud. Large objects are split into *parts* sized within
//! the provider's verified limits. Each part is independently uploaded, checksummed (BLAKE3 of
//! the stored bytes) and resumable, so an interrupted upload only loses the in-flight part.
//!
//! When a vault is unlocked, objects are encrypted with `rustidrive-encryption` before they
//! reach any provider; providers only ever see ciphertext.

pub mod manifest;
pub mod memory;
pub mod local;
pub mod object;
pub mod provider;

pub use manifest::{ObjectManifest, PartRef};
pub use provider::{Capabilities, HealthStatus, StorageProvider};
pub use object::{ObjectStore, ProgressFn};

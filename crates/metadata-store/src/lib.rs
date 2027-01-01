//! # rustidrive-metadata-store
//!
//! SQLite-backed local metadata. Every mutation runs inside a transaction and the database
//! uses WAL journaling, so a crash or power loss never leaves a half-applied index update.
//!
//! Schema versioning is handled by [`migrate`]; a database whose schema is *newer* than this
//! build understands is refused rather than downgraded.

pub mod model;
pub mod repository;
pub mod schema;
pub mod sqlite;

pub use model::*;
pub use repository::{MetadataRepository, SyncBase};
pub use sqlite::SqliteRepository;

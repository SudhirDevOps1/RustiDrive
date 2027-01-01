//! # rustidrive-sync-engine
//!
//! Synchronises the file index between devices using the storage provider as the transport.
//!
//! * The remote index is a signed-by-AEAD (when a vault exists) snapshot stored as a tagged
//!   blob. Every device publishes a new snapshot only when its merged view differs.
//! * Merging is three-way (common base, local, remote). Changes made on one side only are
//!   applied; simultaneous edits produce a **conflict copy** instead of overwriting.
//! * Deletions are tombstones (kept 30 days) so a device that was offline learns about them.
//! * Node versions are Lamport clocks: `version = max(seen) + 1`, with the modifying device id
//!   as a tie-breaker, so ordering is consistent on every device.

pub mod merge;
pub mod snapshot;
pub mod engine;

pub use engine::{SyncEngine, SyncReport};
pub use merge::{merge, Action, Conflict};
pub use snapshot::{IndexEntry, IndexSnapshot, INDEX_TAG};

//! # rustidrive-cache-engine
//!
//! Keeps recently used and pinned files available offline.
//!
//! * On-demand: files are cached when opened/downloaded, never bulk-cached.
//! * Bounded: a byte limit triggers least-recently-used eviction. Pinned and *dirty*
//!   (locally modified, not yet uploaded) entries are never evicted.
//! * Integrity: every cached file records its size and BLAKE3 digest; `verify` re-checks.
//! * Encrypted cache: when enabled, cache files are stored in the RDF1 format under a random
//!   cache key held by the OS credential store (or a 0600 key file on Linux).

pub mod engine;
pub mod lru;

pub use engine::CacheEngine;
pub use lru::select_evictions;

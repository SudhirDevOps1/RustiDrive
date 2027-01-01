//! # rustidrive-transfer-engine
//!
//! Persistent, bounded upload/download queue.
//!
//! * Every transfer is a row in SQLite (`transfers`), so a crash leaves a resumable record.
//! * At most `max_concurrent` workers run; each worker streams (never buffers a whole file).
//! * Uploads resume at part granularity: after each confirmed part the partial manifest is
//!   saved, and a restart skips the parts already stored.
//! * Failures retry with exponential backoff (capped) and respect Telegram flood waits.
//! * Pause/cancel/retry/priority operate on the queue; cancellation removes in-flight state
//!   and never marks partial content as complete.
//! * Bandwidth is limited by a token bucket applied at the provider boundary.

pub mod engine;
pub mod limiter;

pub use engine::{TransferEngine, TransferEvent, TransferEngineConfig};
pub use limiter::{RateLimiter, ThrottledProvider};

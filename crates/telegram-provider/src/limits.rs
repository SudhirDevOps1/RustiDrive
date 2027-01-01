//! Verified Telegram limits. Sources: core.telegram.org/api/files, telegram.org/blog/telegram-premium,
//! and observed `FILE_PARTS_INVALID` behaviour documented in docs/TELEGRAM_SETUP.md.
//!
//! RustiDrive never claims unlimited storage: it reports the account's real per-part limit and the
//! total size actually used.

/// Maximum bytes per `upload.saveBigFilePart` / `upload.getFile` chunk (512 KiB).
pub const STREAM_CHUNK_BYTES: u32 = 512 * 1024;
/// Non-premium accounts: 2000 MiB per file.
pub const MAX_PART_STANDARD_BYTES: u64 = 2000 * 1024 * 1024;
/// Premium accounts: 4000 MiB per file.
pub const MAX_PART_PREMIUM_BYTES: u64 = 4000 * 1024 * 1024;
/// Practical ceiling on 512 KiB parts per file (`FILE_PARTS_INVALID` above this).
pub const MAX_PARTS_PER_FILE: u64 = 4000;
/// Default storage part size: 3904 × 512 KiB, safely below `MAX_PARTS_PER_FILE`.
pub const DEFAULT_PART_BYTES: u64 = 1900 * 1024 * 1024;
/// Minimum upload chunk granularity.
pub const MIN_CHUNK_BYTES: u32 = 4 * 1024;

/// Returns the per-part byte limit for the account.
pub fn part_limit(premium: bool) -> u64 {
    if premium {
        MAX_PART_PREMIUM_BYTES
    } else {
        MAX_PART_STANDARD_BYTES
    }
}

/// Clamps a requested part size to what the account can actually store.
pub fn clamp_part_size(requested: u64, premium: bool) -> u64 {
    let limit = part_limit(premium).min(MAX_PARTS_PER_FILE * STREAM_CHUNK_BYTES as u64);
    requested.max(STREAM_CHUNK_BYTES as u64).min(limit)
}

/// Splits a stored byte length into chunks of at most `STREAM_CHUNK_BYTES`.
pub fn plan_chunks(len: u64, chunk: u32) -> Vec<(i32, u64, u32)> {
    let chunk = chunk.clamp(MIN_CHUNK_BYTES, STREAM_CHUNK_BYTES);
    let mut out = Vec::new();
    let mut off = 0u64;
    let mut idx = 0i32;
    while off < len {
        let n = (chunk as u64).min(len - off) as u32;
        out.push((idx, off, n));
        off += n as u64;
        idx += 1;
    }
    out
}

/// Parses `FLOOD_WAIT_42` style error names into seconds.
pub fn flood_wait_seconds(name: &str) -> Option<u64> {
    name.rsplit('_').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_documented_values() {
        assert_eq!(part_limit(false), 2_097_152_000);
        assert_eq!(part_limit(true), 4_194_304_000);
        assert_eq!(clamp_part_size(u64::MAX, false), MAX_PARTS_PER_FILE * 512 * 1024);
        assert_eq!(clamp_part_size(10, true), 512 * 1024);
        assert!(DEFAULT_PART_BYTES / STREAM_CHUNK_BYTES as u64 <= MAX_PARTS_PER_FILE);
    }

    #[test]
    fn chunk_plan_has_no_empty_tail() {
        let plan = plan_chunks(1_100_000, STREAM_CHUNK_BYTES);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[2].2, 1_100_000 - 2 * 524_288);
        assert!(plan_chunks(0, STREAM_CHUNK_BYTES).is_empty());
    }

    #[test]
    fn parses_flood_wait() {
        assert_eq!(flood_wait_seconds("FLOOD_WAIT_42"), Some(42));
        assert_eq!(flood_wait_seconds("FLOOD_PREMIUM_WAIT_7"), Some(7));
        assert_eq!(flood_wait_seconds("FILE_PARTS_INVALID"), None);
    }
}

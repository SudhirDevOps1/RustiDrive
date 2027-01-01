//! Pure LRU selection: given entries `(id, size, atime, pinned, dirty)` and a budget, picks
//! the entries to evict (oldest first) until `used - evicted <= limit`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LruEntry {
    pub id: i64,
    pub size: u64,
    pub atime: i64,
    pub pinned: bool,
    pub dirty: bool,
}

/// Returns the ids to evict. Never returns pinned or dirty entries; may return fewer than
/// needed (and leave the cache over the limit) when everything remaining is protected.
pub fn select_evictions(entries: &[LruEntry], limit: u64) -> Vec<i64> {
    let used: u64 = entries.iter().map(|e| e.size).sum();
    if used <= limit {
        return Vec::new();
    }
    let mut candidates: Vec<&LruEntry> = entries.iter().filter(|e| !e.pinned && !e.dirty).collect();
    candidates.sort_by_key(|e| e.atime);
    let mut to_free = used - limit;
    let mut out = Vec::new();
    for e in candidates {
        if to_free == 0 {
            break;
        }
        out.push(e.id);
        to_free = to_free.saturating_sub(e.size);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_first() {
        let e = vec![LruEntry { id: 1, size: 50, atime: 3, pinned: false, dirty: false }, LruEntry { id: 2, size: 50, atime: 1, pinned: false, dirty: false }, LruEntry { id: 3, size: 50, atime: 2, pinned: false, dirty: false }];
        assert_eq!(select_evictions(&e, 100), vec![2]);
        assert_eq!(select_evictions(&e, 50), vec![2, 3]);
        assert!(select_evictions(&e, 150).is_empty());
    }

    #[test]
    fn protects_pinned_and_dirty() {
        let e = vec![LruEntry { id: 1, size: 50, atime: 1, pinned: true, dirty: false }, LruEntry { id: 2, size: 50, atime: 2, pinned: false, dirty: true }, LruEntry { id: 3, size: 50, atime: 3, pinned: false, dirty: false }];
        assert_eq!(select_evictions(&e, 0), vec![3]);
    }
}

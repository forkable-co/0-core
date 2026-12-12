//! Bounded transaction de-duplication.
//!
//! The homeserver retries a transaction (same `txn_id`) until the appservice 200s it, so handling
//! must be idempotent — event dispatch must run at most once per transaction. This records
//! recently-seen ids and tells the handler whether a transaction is new.
//!
//! In-memory and per-process: enough to absorb a homeserver's retry window. A durable/shared store
//! is only needed if the appservice is ever sharded.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

const DEFAULT_CAPACITY: usize = 4096;

/// A bounded set of recently-seen transaction ids with FIFO eviction. Cloneable and cheap to share
/// (an `Arc` inside), so it lives in the router state.
#[derive(Clone)]
pub struct Dedup {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    seen: HashSet<String>,
    order: VecDeque<String>,
    cap: usize,
}

impl Dedup {
    /// A dedup store holding the most recent [`DEFAULT_CAPACITY`] transaction ids.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CAPACITY)
    }

    /// A dedup store holding the most recent `cap` ids (`cap` is clamped to at least 1).
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                seen: HashSet::new(),
                order: VecDeque::new(),
                cap: cap.max(1),
            })),
        }
    }

    /// Record `txn_id`. Returns `true` if it had already been seen (a retry to skip), `false` if it
    /// is new (the caller should process it).
    pub fn seen_before(&self, txn_id: &str) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.seen.contains(txn_id) {
            return true;
        }
        g.order.push_back(txn_id.to_owned());
        g.seen.insert(txn_id.to_owned());
        while g.order.len() > g.cap {
            if let Some(evicted) = g.order.pop_front() {
                g.seen.remove(&evicted);
            }
        }
        false
    }
}

impl Default for Dedup {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_id_is_unseen_then_seen() {
        let d = Dedup::new();
        assert!(!d.seen_before("1"), "first sighting is new");
        assert!(d.seen_before("1"), "retry is a duplicate");
        assert!(!d.seen_before("2"), "a different id is new");
    }

    #[test]
    fn evicts_oldest_past_capacity() {
        let d = Dedup::with_capacity(2);
        assert!(!d.seen_before("a"));
        assert!(!d.seen_before("b"));
        // "c" pushes "a" out.
        assert!(!d.seen_before("c"));
        // "a" was evicted, so it reads as new again; "b"/"c" are still remembered.
        assert!(!d.seen_before("a"));
        assert!(d.seen_before("c"));
    }
}

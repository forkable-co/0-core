//! Content-addressed segment storage — the trait the transport and carrier share.
//!
//! Lives in `msg-core` (pure) so both `msg-net` (the server that serves segments) and
//! `msg-carrier` (the durable backend) can depend on it without a dependency cycle — the
//! same place evo keeps its `CarrierStore` (in the pure `sovereign` crate, not the net crate).

use crate::{Segment, SegmentId};

/// Errors from a segment store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("stored bytes did not match their content id (corruption)")]
    Corrupt,
    #[error("backing store i/o: {0}")]
    Io(String),
}

/// A content-addressed store of sealed segments. The id is always `SegmentId::of(&segment)`,
/// so a stored segment self-verifies on read and content-addressing dedups writes.
pub trait CarrierStore {
    fn put(&mut self, segment: Segment) -> Result<SegmentId, StoreError>;
    fn get(&self, id: SegmentId) -> Result<Option<Segment>, StoreError>;
    fn has(&self, id: SegmentId) -> Result<bool, StoreError>;
    fn len(&self) -> Result<usize, StoreError>;
    fn is_empty(&self) -> Result<bool, StoreError> {
        Ok(self.len()? == 0)
    }
}

/// In-memory store — the test/dev backing. The durable `FileStore` (atomic temp-write-then-
/// rename, filename = content hash) lives in `msg-carrier`, ported from evo-seeder.
#[derive(Default)]
pub struct MemoryStore {
    segments: std::collections::HashMap<[u8; 32], Segment>,
}

impl MemoryStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl CarrierStore for MemoryStore {
    fn put(&mut self, segment: Segment) -> Result<SegmentId, StoreError> {
        let id = SegmentId::of(&segment);
        self.segments.insert(id.0, segment);
        Ok(id)
    }

    fn get(&self, id: SegmentId) -> Result<Option<Segment>, StoreError> {
        match self.segments.get(&id.0) {
            None => Ok(None),
            Some(segment) => {
                // Self-verify on read: a stored segment must still hash to its id.
                if SegmentId::of(segment) == id {
                    Ok(Some(segment.clone()))
                } else {
                    Err(StoreError::Corrupt)
                }
            }
        }
    }

    fn has(&self, id: SegmentId) -> Result<bool, StoreError> {
        Ok(self.segments.contains_key(&id.0))
    }

    fn len(&self) -> Result<usize, StoreError> {
        Ok(self.segments.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_roundtrip_and_absence() {
        let mut store = MemoryStore::new();
        let seg = Segment {
            secret_id: [9; 32],
            nonce: [1; 24],
            ciphertext: vec![1, 2, 3],
        };
        let id = store.put(seg.clone()).unwrap_or(SegmentId([0; 32]));
        assert_eq!(store.has(id).ok(), Some(true));
        assert!(store.get(id).ok().flatten().as_ref() == Some(&seg));
        assert_eq!(store.has(SegmentId([0; 32])).ok(), Some(false));
        assert_eq!(store.len().ok(), Some(1));
    }
}

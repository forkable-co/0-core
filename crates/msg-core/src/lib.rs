//! `msg-core` — the pure heart of the peer-to-peer messaging framework.
//!
//! This crate knows nothing about networks or crypto backends. It defines:
//! - [`PublicKey`] / [`ReaderTag`] — identity and per-relationship addressing.
//! - [`Id`] / [`SegmentId`] — content addresses (BLAKE-free: SHA-256 here, to match the
//!   `sha2` dependency the siblings already use; swap to the p2panda `Hash` in `msg-seal`
//!   where segments are actually produced).
//! - [`MsgType`] — the HealthLink `{application, standard, version, event}` 4-tuple, preserved.
//! - [`Envelope`] — the typed, unsealed routing header.
//! - [`Segment`] — the sealed, opaque payload (produced by `msg-seal`, carried by `msg-net`).
//! - [`DeliveryStatus`] — the lifecycle that replaces Evolution's `MessagesLodged` `U→W→P`.
//!
//! See `docs/design.md` §4 for the model and `docs/healthlink-reference.md` §5 for the
//! legacy contract this preserves.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod store;

/// A peer's long-term public key. The modern "mailbox": messages are addressed to a key,
/// and `msg-net` dials that key directly. 32 bytes (Ed25519/X25519-sized).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PublicKey(pub [u8; 32]);

/// A per-relationship opaque recipient tag — `HKDF(ECDH ‖ purpose)`, derived in `msg-seal`.
/// Carried on the wire instead of a public key so the network never sees the social graph
/// (see `docs/design.md` §3). `purpose` lets care vs research access be revoked independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReaderTag(pub [u8; 32]);

/// A content address over arbitrary bytes (SHA-256). Stable, self-verifying message id —
/// replaces the legacy `yyyyMMddhhmmss` message id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Id(pub [u8; 32]);

impl Id {
    /// Content-address the given bytes.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        let mut h = Sha256::new();
        h.update(bytes);
        Self(h.finalize().into())
    }
}

/// Content address of a sealed [`Segment`]: `H(secret_id ‖ nonce ‖ ciphertext)`.
/// A carrier names each stored file by this, so reads self-verify (evo-seeder pattern).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SegmentId(pub [u8; 32]);

impl SegmentId {
    /// Derive the id of a segment from its three parts.
    #[must_use]
    pub fn of(segment: &Segment) -> Self {
        let mut h = Sha256::new();
        h.update(segment.secret_id);
        h.update(segment.nonce);
        h.update(&segment.ciphertext);
        Self(h.finalize().into())
    }
}

/// The HealthLink message-type 4-tuple, preserved verbatim so existing clinical payloads
/// (HL7 v2, HL3, CDA) route unchanged. Example: `{ "SPECAUTH", "HL7", "2.3.1", "SAR^Z01" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MsgType {
    pub application: String,
    pub standard: String,
    pub version: String,
    pub event: String,
}

/// The unsealed routing header. Travels with — but separate from — the sealed [`Segment`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// Content-addressed id of the sealed payload this envelope routes.
    pub message_id: Id,
    pub sender: PublicKey,
    /// To + Cc, as per HealthLink (1 To + up to 4 Cc historically; not capped here).
    pub recipients: Vec<ReaderTag>,
    pub msg_type: MsgType,
    /// Unix milliseconds. Transport metadata only; clinical timestamps live in the payload.
    pub created_at: u64,
    /// Threading: the message this one replies to, if any.
    pub reply_to: Option<Id>,
}

/// The sealed, opaque payload. Produced by `msg-seal`, carried by `msg-net`, held by
/// `msg-carrier`. The transport never looks inside `ciphertext`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// Which group secret sealed this (p2panda-encryption `GroupSecretId`), 32 bytes.
    pub secret_id: [u8; 32],
    /// XChaCha20-Poly1305 nonce, 24 bytes.
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

/// How a message was delivered to a given recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryPath {
    /// Dialed the recipient's endpoint directly (the primary path).
    Direct,
    /// Left with a carrier peer for the recipient to collect while offline.
    Carrier,
}

/// HL7-style acknowledgement code, round-tripped from the recipient (`AA`/`AR`/`AE` → …).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AckCode {
    Accepted,
    Rejected,
    Error,
}

impl AckCode {
    /// A stable one-byte encoding, mixed into the bytes a receipt signature covers so the code
    /// cannot be altered without breaking the signature.
    #[must_use]
    pub fn as_u8(self) -> u8 {
        match self {
            AckCode::Accepted => 0,
            AckCode::Rejected => 1,
            AckCode::Error => 2,
        }
    }
}

/// A non-repudiable delivery receipt: the recipient's signature over `(message_id, code)` under
/// its long-term **org** key. This is what replaces reliance on a broker's `MessagesLodged`
/// status — the sender keeps it as cryptographic proof the recipient acknowledged the message
/// (`docs/design.md` §5.1). Verified against the org key the sender has pinned for the recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedReceipt {
    pub message_id: Id,
    pub code: AckCode,
    /// The recipient's org public key (ed25519) that produced `sig`.
    pub signer: [u8; 32],
    pub sig: Vec<u8>,
}

/// The delivery lifecycle — replaces Evolution's `MessagesLodged` `U→W→P` + ack machine.
///
/// Each transition MUST be an explicit, observed event, never inferred from "written to a
/// store" — see the "publishing is not sending" / "receiving is not holding" lessons in
/// `docs/design.md` §6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    /// Sealed and queued; not yet handed to the recipient or a carrier. (legacy `U`)
    Pending,
    /// Handed off over the given path; recipient has the bytes. (legacy `W`)
    Delivered(DeliveryPath),
    /// Recipient acknowledged. Terminal-happy.
    Acked(AckCode),
    /// Could not be delivered or was rejected. (legacy `P`)
    Failed,
}

impl DeliveryStatus {
    /// A status is terminal once it is `Acked` or `Failed`; `Pending`/`Delivered` still expect
    /// progress. Callers use this to decide whether retry/carrier fallback is still owed.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, DeliveryStatus::Acked(_) | DeliveryStatus::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_id_is_deterministic_and_covers_all_parts() {
        let a = Segment {
            secret_id: [1; 32],
            nonce: [2; 24],
            ciphertext: vec![3, 4, 5],
        };
        let b = Segment {
            secret_id: [1; 32],
            nonce: [2; 24],
            ciphertext: vec![3, 4, 6],
        };
        assert_eq!(SegmentId::of(&a), SegmentId::of(&a));
        assert_ne!(
            SegmentId::of(&a),
            SegmentId::of(&b),
            "ciphertext must affect the id"
        );
    }

    #[test]
    fn delivery_status_terminality() {
        assert!(!DeliveryStatus::Pending.is_terminal());
        assert!(!DeliveryStatus::Delivered(DeliveryPath::Direct).is_terminal());
        assert!(DeliveryStatus::Acked(AckCode::Accepted).is_terminal());
        assert!(DeliveryStatus::Failed.is_terminal());
    }
}

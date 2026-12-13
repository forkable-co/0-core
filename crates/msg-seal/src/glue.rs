//! The trait glue `p2panda-encryption` requires — ported from evo's `sovereign/src/seal/glue.rs`
//! (evo's own code over p2panda's MIT/Apache API, not a copy of diaswarm's AGPL group layer).
//!
//! The data-encryption group scheme is generic over six parameters
//! (`EncryptionGroup<ID, OP, PKI, DGM, KMG, ORD>`). Four come straight from p2panda
//! (`OP = p2panda_core::Hash`, `PKI = KeyRegistry`, `KMG = KeyManager`); two — the
//! [`GroupMembership`] algorithm and the [`Ordering`] — the application supplies. This is the
//! minimal pair the traits dictate.
//!
//! **Why it is this small.** A clinical message is never a group *application* message — it is
//! sealed on the side with `encrypt_data` under the current group secret and names the secret
//! that opens it. So the only messages through this orderer are *control* messages: one per
//! grant or per revoke/rotation, not one per record. Membership is "a set of members plus a
//! tombstone of who was removed"; the orderer is "a head to hang the next control message off,
//! and a queue that waits until we are welcomed". No concurrent-membership judgement lives here
//! (membership is decided in the grant, by the owner).

use std::collections::{HashMap, HashSet, VecDeque};
use std::convert::Infallible;

use p2panda_core::Hash;
use p2panda_encryption::crypto::xchacha20::XAeadNonce;
use p2panda_encryption::data_scheme::{ControlMessage, DirectMessage, GroupSecretId};
use p2panda_encryption::traits::{
    GroupMembership, GroupMessage, GroupMessageContent, IdentityHandle, Ordering,
};
use serde::{Deserialize, Serialize};

/// A group member is named by a 32-byte **reader tag**, never by a public key.
///
/// A `ControlMessage::Add { added }` publishes this identifier in the clear, so what it is
/// decides whether a grant leaks the clinician↔patient social graph. A raw public key would
/// be identical in every owner's log and cluster a clinician's whole panel; the tag is
/// per-relationship (`HKDF(ECDH(owner, reader) ‖ purpose)`, derived identically on both sides),
/// so one relationship has one opaque identifier and nothing links a reader across owners.
///
/// Valid as a member id because [`IdentityHandle`] asks only for `Copy + Debug + Eq + Hash`.
/// Byte-convertible to [`msg_core::ReaderTag`] (the wire/envelope form) via its `.0`.
pub type MemberId = ReaderTag;

/// Control-message ids are content hashes, which is what `p2panda_core::Hash` is.
pub type OperationId = Hash;

/// A per-relationship, cross-owner-unlinkable name for a group member. The bytes are supplied
/// by the caller (derived from the shared secret). `[0u8; 32]` is reserved as the orderer's
/// placeholder sender (see [`PLACEHOLDER_SENDER`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, std::hash::Hash, Serialize, Deserialize)]
pub struct ReaderTag(pub [u8; 32]);

impl IdentityHandle for ReaderTag {}

impl std::fmt::Display for ReaderTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for b in &self.0[..4] {
            write!(f, "{b:02x}")?;
        }
        write!(f, "…")
    }
}

impl From<ReaderTag> for msg_core::ReaderTag {
    fn from(tag: ReaderTag) -> Self {
        msg_core::ReaderTag(tag.0)
    }
}

impl From<msg_core::ReaderTag> for ReaderTag {
    fn from(tag: msg_core::ReaderTag) -> Self {
        ReaderTag(tag.0)
    }
}

/// Decentralised group membership: who currently reads, and who was revoked.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Membership;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct MembershipState {
    /// Who may currently decrypt newly-sealed segments.
    pub members: HashSet<MemberId>,
    /// Who has been revoked, **kept after they leave** — the member set alone cannot tell
    /// "never granted" from "granted then revoked", and those have opposite answers for any
    /// path that would re-grant automatically. `#[serde(default)]` so older state still loads.
    #[serde(default)]
    pub revoked: HashSet<MemberId>,
}

impl GroupMembership<MemberId, OperationId> for Membership {
    type State = MembershipState;
    type Error = Infallible;

    fn create(_me: MemberId, initial: &[MemberId]) -> Result<Self::State, Self::Error> {
        Ok(MembershipState {
            members: initial.iter().copied().collect(),
            revoked: HashSet::new(),
        })
    }

    /// The joiner adds *itself*. The welcome carries the adder's member set taken **before**
    /// the add, so a joiner handed that history is looking at a group it is not yet in — and
    /// `Group` decides whether it is welcomed by asking `members().contains(my_id)`.
    fn from_welcome(me: MemberId, mut y: Self::State) -> Result<Self::State, Self::Error> {
        y.members.insert(me);
        Ok(y)
    }

    fn add(
        mut y: Self::State,
        _adder: MemberId,
        added: MemberId,
        _op: OperationId,
    ) -> Result<Self::State, Self::Error> {
        y.members.insert(added);
        Ok(y)
    }

    fn remove(
        mut y: Self::State,
        _remover: MemberId,
        removed: &MemberId,
        _op: OperationId,
    ) -> Result<Self::State, Self::Error> {
        y.members.remove(removed);
        // Write the tombstone here, not in the caller, so no removal path can skip it.
        y.revoked.insert(*removed);
        Ok(y)
    }

    fn members(y: &Self::State) -> Result<HashSet<MemberId>, Self::Error> {
        Ok(y.members.clone())
    }
}

/// A group message: a control message with the direct messages that ride with it, or — never
/// constructed here — an application message. The application variant exists only because the
/// [`GroupMessage`] trait requires `content()` to be able to return it; records are sealed into
/// segments with `encrypt_data` instead, so no record is ever a group message.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Message {
    Control {
        id: OperationId,
        sender: MemberId,
        dependencies: Vec<OperationId>,
        control: ControlMessage<MemberId>,
        direct: Vec<DirectMessage<MemberId, OperationId, Membership>>,
    },
    Application {
        id: OperationId,
        sender: MemberId,
        dependencies: Vec<OperationId>,
        secret_id: GroupSecretId,
        nonce: XAeadNonce,
        ciphertext: Vec<u8>,
    },
}

impl Message {
    pub fn id(&self) -> OperationId {
        match self {
            Message::Control { id, .. } | Message::Application { id, .. } => *id,
        }
    }

    pub fn sender(&self) -> MemberId {
        match self {
            Message::Control { sender, .. } | Message::Application { sender, .. } => *sender,
        }
    }

    pub fn dependencies(&self) -> &[OperationId] {
        match self {
            Message::Control { dependencies, .. } | Message::Application { dependencies, .. } => {
                dependencies
            }
        }
    }

    /// Stamp the real sender and a content-derived id, then return the message.
    ///
    /// The orderer cannot do this — the [`Ordering`] trait hands it no identity — so a freshly
    /// built message carries [`PLACEHOLDER_SENDER`] and a placeholder id until the caller (which
    /// does hold the member id) stamps it on the way out. The sender is written **before** the
    /// id is hashed, so two members publishing identical control messages do not collide.
    pub fn stamp(mut self, sender: MemberId) -> Result<Self, crate::SealError> {
        match &mut self {
            Message::Control { sender: s, .. } | Message::Application { sender: s, .. } => {
                *s = sender;
            }
        }
        let id = self.content_id()?;
        match &mut self {
            Message::Control { id: i, .. } | Message::Application { id: i, .. } => *i = id,
        }
        Ok(self)
    }

    /// The content hash that ids a message: CBOR over everything *except* the id field.
    ///
    /// CBOR, not JSON, because a [`DirectMessage`] carries a map with non-string keys that JSON
    /// cannot encode; and the error is surfaced, never swallowed into empty bytes (which would
    /// hash every message to the same id).
    fn content_id(&self) -> Result<OperationId, crate::SealError> {
        let bytes = match self {
            Message::Control {
                sender,
                dependencies,
                control,
                direct,
                ..
            } => p2panda_core::cbor::encode_cbor(&Canonical::Control {
                sender,
                dependencies,
                control,
                direct,
            }),
            Message::Application {
                sender,
                dependencies,
                secret_id,
                nonce,
                ciphertext,
                ..
            } => p2panda_core::cbor::encode_cbor(&Canonical::Application {
                sender,
                dependencies,
                secret_id,
                nonce,
                ciphertext,
            }),
        }
        .map_err(|e| crate::SealError::Encode(e.to_string()))?;
        Ok(Hash::digest(&bytes))
    }
}

/// [`Message`] without its id — the shape the id is a hash of. The id field is *excluded*
/// rather than zeroed, so the hash depends on no placeholder value.
#[derive(Serialize)]
enum Canonical<'a> {
    Control {
        sender: &'a MemberId,
        dependencies: &'a [OperationId],
        control: &'a ControlMessage<MemberId>,
        direct: &'a [DirectMessage<MemberId, OperationId, Membership>],
    },
    Application {
        sender: &'a MemberId,
        dependencies: &'a [OperationId],
        secret_id: &'a GroupSecretId,
        nonce: &'a XAeadNonce,
        ciphertext: &'a [u8],
    },
}

impl GroupMessage<MemberId, OperationId, Membership> for Message {
    fn id(&self) -> OperationId {
        Message::id(self)
    }

    fn sender(&self) -> MemberId {
        Message::sender(self)
    }

    fn content(&self) -> GroupMessageContent<MemberId> {
        match self {
            Message::Control { control, .. } => GroupMessageContent::Control(control.clone()),
            Message::Application {
                ciphertext,
                nonce,
                secret_id,
                ..
            } => GroupMessageContent::Application {
                ciphertext: ciphertext.clone(),
                nonce: *nonce,
                group_secret_id: *secret_id,
            },
        }
    }

    fn direct_messages(&self) -> Vec<DirectMessage<MemberId, OperationId, Membership>> {
        match self {
            Message::Control { direct, .. } => direct.clone(),
            Message::Application { .. } => Vec::new(),
        }
    }
}

/// Ordering: a head to hang the next control message off, and a queue that waits to be welcomed.
/// Causal ordering across peers is deliberately not here — it belongs to the delivery layer.
/// There is exactly one writer of control messages per group (the owner), so the control
/// history is a line and its tip is its last element.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Order;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct OrderState {
    heads: Vec<OperationId>,
    seen: HashSet<OperationId>,
    queue: VecDeque<OperationId>,
    messages: HashMap<OperationId, Message>,
    welcomed: bool,
}

impl OrderState {
    /// Record a message and make it the new head.
    fn saw(&mut self, id: OperationId) {
        if self.seen.insert(id) {
            self.heads = vec![id];
        }
    }
}

impl Ordering<MemberId, OperationId, Membership> for Order {
    type State = OrderState;
    type Error = Infallible;
    type Message = Message;

    fn next_control_message(
        y: Self::State,
        control: &ControlMessage<MemberId>,
        direct: &[DirectMessage<MemberId, OperationId, Membership>],
    ) -> Result<(Self::State, Self::Message), Self::Error> {
        let dependencies = y.heads.clone();
        Ok((
            y,
            Message::Control {
                id: placeholder_id(),
                sender: PLACEHOLDER_SENDER,
                dependencies,
                control: control.clone(),
                direct: direct.to_vec(),
            },
        ))
    }

    fn next_application_message(
        y: Self::State,
        secret_id: GroupSecretId,
        nonce: XAeadNonce,
        ciphertext: Vec<u8>,
    ) -> Result<(Self::State, Self::Message), Self::Error> {
        let dependencies = y.heads.clone();
        Ok((
            y,
            Message::Application {
                id: placeholder_id(),
                sender: PLACEHOLDER_SENDER,
                dependencies,
                secret_id,
                nonce,
                ciphertext,
            },
        ))
    }

    fn queue(mut y: Self::State, message: &Self::Message) -> Result<Self::State, Self::Error> {
        let id = message.id();
        y.messages.insert(id, message.clone());
        y.queue.push_back(id);
        Ok(y)
    }

    fn set_welcome(
        mut y: Self::State,
        message: &Self::Message,
    ) -> Result<Self::State, Self::Error> {
        y.welcomed = true;
        y.saw(message.id());
        Ok(y)
    }

    fn next_ready_message(
        mut y: Self::State,
    ) -> Result<(Self::State, Option<Self::Message>), Self::Error> {
        if !y.welcomed {
            return Ok((y, None));
        }
        let next = y
            .queue
            .pop_front()
            .and_then(|id| y.messages.get(&id).cloned());
        Ok((y, next))
    }
}

/// The sender the orderer stamps on a freshly built message, before the caller replaces it in
/// [`Message::stamp`]. Reserved: a real reader tag is never all-zero in practice.
pub const PLACEHOLDER_SENDER: MemberId = ReaderTag([0u8; 32]);

/// A placeholder id for a freshly built message, replaced by [`Message::stamp`].
fn placeholder_id() -> OperationId {
    Hash::digest([])
}

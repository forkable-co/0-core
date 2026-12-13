//! `msg-seal` — grant/revoke-by-key and payload sealing over `p2panda-encryption`.
//!
//! Ported from evo's `sovereign/src/seal`. An owner runs a long-lived **encryption group** whose
//! secret only they and their granted readers hold. The group scheme gives the three operations:
//!
//! - **grant** = [`SovereignGroup::grant`] adds a reader (their key bundle is registered, the
//!   current secret wrapped toward them). Access is now "they hold a key", nothing more.
//! - **revoke** = [`SovereignGroup::revoke`] removes the reader and rotates to a **new** secret
//!   the removed reader was never given. The next segment is sealed under that new secret.
//! - **seal** = [`SovereignGroup::seal`] encrypts a payload under the *current* secret
//!   (XChaCha20-Poly1305, fresh nonce) and records which secret opens it, into a plain
//!   [`msg_core::Segment`]. A payload is never a group message, so sealing cost does not grow
//!   with history.
//!
//! "Lose today, keep finished days" falls out: a revoked reader keeps every segment sealed under
//! a secret they already hold and cannot open any sealed after the rotation.
//!
//! The sealed [`msg_core::Segment`] is byte-identical to what `msg-net` carries and `msg-carrier`
//! holds (`GroupSecretId = [u8;32]`, `XAeadNonce = [u8;24]`), so no conversion is needed.

mod glue;

pub use glue::{MemberId, Message, OperationId, ReaderTag};

// Re-exported so callers (e.g. the send facade) can name these without a direct
// `p2panda-encryption` dependency.
pub use p2panda_encryption::Rng;
pub use p2panda_encryption::key_bundle::LongTermKeyBundle;
pub use p2panda_encryption::key_manager::KeyManagerState;

/// The stable 32-byte identity fingerprint of a published key bundle — its X25519 identity
/// key. This is the *org identity* the directory pins an HPI facility to
/// (`msg-directory`): prekeys rotate, but a counterparty's identity key does not, so pinning
/// it catches a swapped recipient while leaving ordinary prekey rotation alone.
#[must_use]
pub fn bundle_identity(bundle: &LongTermKeyBundle) -> [u8; 32] {
    use p2panda_encryption::traits::KeyBundle as _;
    *bundle.identity_key().as_bytes()
}

/// Encode a grant [`Message`] for transport (CBOR), to carry in `msg-net`'s opaque `Grant`.
pub fn encode_message(message: &Message) -> Result<Vec<u8>, SealError> {
    p2panda_core::cbor::encode_cbor(message).map_err(|e| SealError::Encode(e.to_string()))
}

/// Decode a grant [`Message`] received over the wire.
pub fn decode_message(bytes: &[u8]) -> Result<Message, SealError> {
    p2panda_core::cbor::decode_cbor(bytes).map_err(|e| SealError::Encode(e.to_string()))
}

use p2panda_encryption::crypto::x25519::SecretKey;
use p2panda_encryption::crypto::xchacha20::XAeadNonce;
use p2panda_encryption::data_scheme::{
    EncryptionGroup, GroupSecretId, GroupState, decrypt_data, encrypt_data,
};
use p2panda_encryption::key_bundle::Lifetime;
use p2panda_encryption::key_manager::KeyManager;
use p2panda_encryption::key_registry::KeyRegistry;
use p2panda_encryption::traits::{GroupMembership, PreKeyManager};

use glue::{Membership, MembershipState, Order, OrderState};
use msg_core::Segment;

/// The fully-applied data-encryption group for the message stream.
type Group =
    EncryptionGroup<MemberId, OperationId, KeyRegistry<MemberId>, Membership, KeyManager, Order>;
type State =
    GroupState<MemberId, OperationId, KeyRegistry<MemberId>, Membership, KeyManager, Order>;

/// What can go wrong in the seal layer. Upstream error types are flattened to strings so this
/// enum stays free of `p2panda-encryption`'s six-parameter generics.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    #[error("no group secret yet — create the group first")]
    NoSecret,
    #[error("this reader was not granted the secret that opens the segment")]
    NotGranted,
    #[error("this grant message does not welcome us into the group")]
    NotWelcomed,
    #[error("segment did not decrypt under the named secret (truncated or tampered)")]
    Undecryptable,
    #[error("crypto: {0}")]
    Crypto(String),
    #[error("group operation: {0}")]
    Group(String),
    #[error("encode: {0}")]
    Encode(String),
}

/// An owner's encryption group: the authority that seals segments and grants/revokes readers.
/// Holds the group state in memory; the owner is the sole writer of control messages.
pub struct SovereignGroup {
    me: MemberId,
    /// `Option` only so an owning group operation can `take()` the state out, run, and put the
    /// new state back — the group scheme consumes and returns state by value. `Some` between
    /// calls; a failed `grant`/`revoke` is the one case it is left `None`, because
    /// `p2panda-encryption` consumes the state into a failed operation.
    state: Option<State>,
    rng: Rng,
}

impl SovereignGroup {
    /// Mint a fresh long-term encryption identity: the private half stays in the returned
    /// [`KeyManagerState`] (persist it; a reboot as a new identity voids every grant), the
    /// public [`LongTermKeyBundle`] is what a counterparty registers to be granted.
    pub fn new_identity(rng: &Rng) -> Result<(KeyManagerState, LongTermKeyBundle), SealError> {
        let secret = SecretKey::from_rng(rng).map_err(|e| SealError::Crypto(e.to_string()))?;
        let manager = KeyManager::init(&secret).map_err(|e| SealError::Crypto(e.to_string()))?;
        let manager = KeyManager::rotate_prekey(manager, Lifetime::default(), rng)
            .map_err(|e| SealError::Crypto(e.to_string()))?;
        let bundle =
            KeyManager::prekey_bundle(&manager).map_err(|e| SealError::Crypto(e.to_string()))?;
        Ok((manager, bundle))
    }

    /// Start a group with this owner as its only member, minting the first group secret. The
    /// caller supplies the key manager (from [`new_identity`](Self::new_identity)) so the
    /// identity a reader was told about is the identity the group actually holds.
    pub fn create(me: MemberId, manager: KeyManagerState, rng: Rng) -> Result<Self, SealError> {
        // `Membership::create` is infallible; destructure the `Infallible` error without panicking.
        let dgm = match Membership::create(me, &[me]) {
            Ok(state) => state,
            Err(never) => match never {},
        };
        let state = Group::init(
            me,
            manager,
            KeyRegistry::<MemberId>::init(),
            dgm,
            OrderState::default(),
        );
        let (state, _welcome) =
            Group::create(state, vec![me], &rng).map_err(|e| SealError::Group(e.to_string()))?;
        Ok(Self {
            me,
            state: Some(state),
            rng,
        })
    }

    /// This group's own published key bundle — the public identity a counterparty registers so
    /// it can be granted, or that a reader registers so it can run the key agreement in our
    /// grant. Derived from the live key manager, so it is this group's real identity.
    pub fn my_bundle(&self) -> Result<LongTermKeyBundle, SealError> {
        let state = self.state.as_ref().ok_or(SealError::NoSecret)?;
        KeyManager::prekey_bundle(&state.dcgka.my_keys)
            .map_err(|e| SealError::Crypto(e.to_string()))
    }

    /// The tag this group is known by inside itself.
    #[must_use]
    pub fn id(&self) -> MemberId {
        self.me
    }

    /// Derive the deterministic reader tag (group member id) for a counterparty, from *our*
    /// identity secret and *their* published key bundle, bound to a `purpose`.
    ///
    /// Both sides compute the **identical** value (X25519 agreement is symmetric), so the tag a
    /// reader is granted under is agreed by key material each side already holds, never passed
    /// out of band. Unique per `(pair, purpose)`, so a reader's care grant and research grant
    /// are distinct members — one revocable without touching the other.
    pub fn derive_reader_tag(
        my_keys: &KeyManagerState,
        their_bundle: &LongTermKeyBundle,
        purpose: &str,
    ) -> Result<ReaderTag, SealError> {
        use p2panda_encryption::traits::{IdentityManager as _, KeyBundle as _};
        let shared = KeyManager::identity_secret(my_keys)
            .calculate_agreement(their_bundle.identity_key())
            .map_err(|e| SealError::Crypto(e.to_string()))?;
        Ok(ReaderTag(reader_tag_from_shared(&shared, purpose)?))
    }

    /// The owner-side convenience for [`derive_reader_tag`](Self::derive_reader_tag): use this
    /// group's own identity secret. Returns the tag to [`grant`](Self::grant) `their_bundle` under.
    pub fn reader_tag(
        &self,
        their_bundle: &LongTermKeyBundle,
        purpose: &str,
    ) -> Result<ReaderTag, SealError> {
        let state = self
            .state
            .as_ref()
            .ok_or_else(|| SealError::Group("group state is mid-operation".to_string()))?;
        Self::derive_reader_tag(&state.dcgka.my_keys, their_bundle, purpose)
    }

    /// Join a group we have been granted access to, by processing the owner's grant message.
    /// This is the **reader side** — it can [`open`](Self::open) segments sealed under a secret
    /// it was granted, but never seals, grants or revokes.
    ///
    /// We start un-welcomed, with no members, and are welcomed only if `grant` actually adds
    /// *us* — trying someone else's grant fails with [`SealError::NotWelcomed`].
    pub fn join(
        me: MemberId,
        my_manager: KeyManagerState,
        subject: MemberId,
        subject_bundle: LongTermKeyBundle,
        grant: &Message,
        rng: Rng,
    ) -> Result<Self, SealError> {
        let registry = KeyRegistry::add_longterm_bundle(
            KeyRegistry::<MemberId>::init(),
            subject,
            subject_bundle,
        )
        .map_err(|e| SealError::Crypto(e.to_string()))?;
        // Un-welcomed, empty membership: the welcome's own processing puts us in.
        let dgm = match Membership::create(me, &[]) {
            Ok(state) => state,
            Err(never) => match never {},
        };
        let state = Group::init(me, my_manager, registry, dgm, OrderState::default());
        let (state, _out) =
            Group::receive(state, grant).map_err(|e| SealError::Group(e.to_string()))?;
        if !state.is_welcomed {
            return Err(SealError::NotWelcomed);
        }
        Ok(Self {
            me,
            state: Some(state),
            rng,
        })
    }

    /// Seal a payload under the **current** group secret and record which secret opens it.
    pub fn seal(&self, plaintext: &[u8]) -> Result<Segment, SealError> {
        let state = self.state.as_ref().ok_or(SealError::NoSecret)?;
        let secret = state.secrets.latest().ok_or(SealError::NoSecret)?;
        let nonce: XAeadNonce = self
            .rng
            .random_array()
            .map_err(|e| SealError::Crypto(e.to_string()))?;
        let ciphertext =
            encrypt_data(plaintext, secret, nonce).map_err(|e| SealError::Crypto(e.to_string()))?;
        Ok(Segment {
            secret_id: secret.id(),
            nonce,
            ciphertext,
        })
    }

    /// Open a segment, if this group holds the secret it names.
    ///
    /// A missing secret is [`SealError::NotGranted`] (never given it, or rotated past); a
    /// present-but-failing decrypt is [`SealError::Undecryptable`] (truncation or tampering).
    pub fn open(&self, segment: &Segment) -> Result<Vec<u8>, SealError> {
        let state = self.state.as_ref().ok_or(SealError::NoSecret)?;
        let secret = state
            .secrets
            .get(&segment.secret_id)
            .ok_or(SealError::NotGranted)?;
        decrypt_data(&segment.ciphertext, secret, segment.nonce)
            .map_err(|_| SealError::Undecryptable)
    }

    /// Grant a reader: register their key bundle and add them to the group. Returns the control
    /// message a carrier broadcasts so the reader can derive the current secret on its device.
    pub fn grant(
        &mut self,
        reader: MemberId,
        bundle: LongTermKeyBundle,
    ) -> Result<Message, SealError> {
        let mut state = self.state.take().ok_or(SealError::NoSecret)?;
        state.dcgka.pki = KeyRegistry::add_longterm_bundle(state.dcgka.pki, reader, bundle)
            .map_err(|e| SealError::Crypto(e.to_string()))?;
        let (state, message) =
            Group::add(state, reader, &self.rng).map_err(|e| SealError::Group(e.to_string()))?;
        self.state = Some(state);
        message.stamp(self.me)
    }

    /// Revoke a reader: remove them and rotate to a new secret they were never given. The next
    /// [`seal`](Self::seal) uses that new secret.
    pub fn revoke(&mut self, reader: MemberId) -> Result<Message, SealError> {
        let state = self.state.take().ok_or(SealError::NoSecret)?;
        let (state, message) =
            Group::remove(state, reader, &self.rng).map_err(|e| SealError::Group(e.to_string()))?;
        self.state = Some(state);
        message.stamp(self.me)
    }

    /// This group's current set of member tags (owner + granted readers). For inspection/tests.
    pub fn members(&self) -> Result<std::collections::HashSet<MemberId>, SealError> {
        let state = self.state.as_ref().ok_or(SealError::NoSecret)?;
        match Membership::members(&state.dcgka.dgm) {
            Ok(members) => Ok(members),
            Err(never) => match never {},
        }
    }

    /// The id of the secret the next [`seal`](Self::seal) would use, if any.
    #[must_use]
    pub fn current_secret_id(&self) -> Option<GroupSecretId> {
        self.state
            .as_ref()?
            .secrets
            .latest()
            .map(|secret| secret.id())
    }

    /// Serialise this group's state so it survives a restart (CBOR). A group that came back as a
    /// fresh identity would void every grant ever made to it.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SealError> {
        let state = self.state.as_ref().ok_or(SealError::NoSecret)?;
        p2panda_core::cbor::encode_cbor(&PersistedRef::of(state))
            .map_err(|e| SealError::Encode(e.to_string()))
    }

    /// Restore a group from [`to_bytes`](Self::to_bytes) bytes, with a fresh rng supplied internally.
    pub fn load(bytes: &[u8]) -> Result<Self, SealError> {
        Self::from_bytes(bytes, Rng::default())
    }

    /// Restore a group previously written by [`to_bytes`](Self::to_bytes).
    pub fn from_bytes(bytes: &[u8], rng: Rng) -> Result<Self, SealError> {
        let persisted: Persisted =
            p2panda_core::cbor::decode_cbor(bytes).map_err(|e| SealError::Encode(e.to_string()))?;
        let me = persisted.my_id;
        Ok(Self {
            me,
            state: Some(persisted.into_state()),
            rng,
        })
    }
}

/// HKDF-SHA256 the 32-byte X25519 shared secret into a reader tag, domain-separated and bound to
/// the grant's `purpose`. This is `msg`'s own derivation on its own label (not byte-compatible
/// with evo's or diaswarm's, by design).
fn reader_tag_from_shared(shared: &[u8; 32], purpose: &str) -> Result<[u8; 32], SealError> {
    let hk = hkdf::Hkdf::<sha2::Sha256>::new(None, shared);
    let info = [b"msg/reader-tag/1:" as &[u8], purpose.as_bytes()].concat();
    let mut tag = [0u8; 32];
    hk.expand(&info, &mut tag)
        .map_err(|e| SealError::Crypto(e.to_string()))?;
    Ok(tag)
}

// --- Persistence ---------------------------------------------------------------------------------
//
// `GroupState`/`DcgkaState` derive `Serialize`, but serde's derive bounds land on the *marker*
// generics (`KeyManager`, `KeyRegistry<ID>`), which derive only `Clone, Debug` — so
// `encode_cbor(&state)` does not compile with production types. Every field of `DcgkaState` is a
// public, concrete, serialisable type, so the way through is to take the state apart and put it
// back together. Written by *reference* because `TwoPartyState`/`SecretBundleState` are `Clone`
// only under `test_utils`.

use p2panda_encryption::data_scheme::SecretBundleState;
use p2panda_encryption::data_scheme::dcgka::DcgkaState;
use p2panda_encryption::key_manager::KeyManagerState as PersistKeyManagerState;
use p2panda_encryption::key_registry::KeyRegistryState;
use p2panda_encryption::two_party::TwoPartyState;

/// The owned, deserialised snapshot; [`into_state`](Persisted::into_state) rebuilds the group state.
#[derive(serde::Deserialize)]
struct Persisted {
    my_id: MemberId,
    pki: KeyRegistryState<MemberId>,
    my_keys: PersistKeyManagerState,
    two_party: std::collections::HashMap<MemberId, TwoPartyState<LongTermKeyBundle>>,
    dgm: MembershipState,
    orderer: OrderState,
    secrets: SecretBundleState,
    is_welcomed: bool,
}

impl Persisted {
    fn into_state(self) -> State {
        State {
            my_id: self.my_id,
            dcgka: DcgkaState {
                pki: self.pki,
                my_keys: self.my_keys,
                my_id: self.my_id,
                two_party: self.two_party,
                dgm: self.dgm,
            },
            orderer: self.orderer,
            secrets: self.secrets,
            is_welcomed: self.is_welcomed,
        }
    }
}

/// The borrowing counterpart — what actually gets written.
#[derive(serde::Serialize)]
struct PersistedRef<'a> {
    my_id: &'a MemberId,
    pki: &'a KeyRegistryState<MemberId>,
    my_keys: &'a PersistKeyManagerState,
    two_party: &'a std::collections::HashMap<MemberId, TwoPartyState<LongTermKeyBundle>>,
    dgm: &'a MembershipState,
    orderer: &'a OrderState,
    secrets: &'a SecretBundleState,
    is_welcomed: bool,
}

impl<'a> PersistedRef<'a> {
    fn of(y: &'a State) -> Self {
        PersistedRef {
            my_id: &y.my_id,
            pki: &y.dcgka.pki,
            my_keys: &y.dcgka.my_keys,
            two_party: &y.dcgka.two_party,
            dgm: &y.dcgka.dgm,
            orderer: &y.orderer,
            secrets: &y.secrets,
            is_welcomed: y.is_welcomed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Full owner→reader flow: grant, seal, the reader opens; revoke rotates the secret so a
    /// reader keeps finished segments but is shut out of everything sealed after the revoke.
    #[test]
    fn grant_seal_open_then_revoke_closes_future_segments() -> Result<(), SealError> {
        // Owner identity + group.
        let p_rng = Rng::default();
        let (p_manager, _p_bundle) = SovereignGroup::new_identity(&p_rng)?;
        let owner_tag = ReaderTag([0xA1; 32]);
        let mut owner = SovereignGroup::create(owner_tag, p_manager, p_rng)?;

        // Reader identity; owner derives the reader's tag and grants it.
        let r_rng = Rng::default();
        let (r_manager, r_bundle) = SovereignGroup::new_identity(&r_rng)?;
        let reader_tag = owner.reader_tag(&r_bundle, "care-relationship")?;
        let owner_bundle = owner.my_bundle()?;
        let grant = owner.grant(reader_tag, r_bundle)?;
        let reader = SovereignGroup::join(
            reader_tag,
            r_manager,
            owner_tag,
            owner_bundle,
            &grant,
            r_rng,
        )?;

        // A segment sealed after the grant opens for the reader, byte-for-byte.
        let before = owner.seal(b"HL7|lab-result|granted")?;
        assert_eq!(reader.open(&before)?, b"HL7|lab-result|granted");

        // Persistence round-trips a reader across a restart.
        let reader = SovereignGroup::load(&reader.to_bytes()?)?;
        assert_eq!(reader.open(&before)?, b"HL7|lab-result|granted");

        // Revoke rotates the secret; the reader keeps `before` but is shut out of `after`.
        owner.revoke(reader_tag)?;
        let after = owner.seal(b"HL7|lab-result|after-revoke")?;
        assert_eq!(
            reader.open(&before)?,
            b"HL7|lab-result|granted",
            "finished days are kept"
        );
        assert!(
            matches!(reader.open(&after), Err(SealError::NotGranted)),
            "a revoked reader cannot open a segment sealed after the rotation"
        );
        Ok(())
    }
}

//! `msg-client` — the end-to-end messaging facade.
//!
//! A [`Station`] is one PMS instance: a single persistent endpoint that both **sends** and
//! **receives**. Sending seals a payload and grants the recipient (`msg-seal`), then delivers
//! the sealed segment directly over iroh (`msg-net`). Receiving processes grants (joining each
//! sender's group) and opens the mail addressed to it.
//!
//! Resolving a recipient's identity (`msg-directory`) is the caller's step — it yields the
//! recipient's key bundle and [`Peer`], which [`Station::send`] consumes.
//!
//! **The handshake is two-phase by nature** — you cannot deliver sealed mail someone cannot yet
//! open. [`Station::send`] sends the grant, then retries delivery while the recipient processes
//! it (a recipient runs [`Station::process_grants`] on a receive loop).

use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::SecretKey;
use serde::{Deserialize, Serialize};

use msg_core::store::MemoryStore;
use msg_core::{DeliveryPath, PublicKey, Segment, SegmentId};
use msg_net::Node;
use msg_seal::{KeyManagerState, Message, Rng, SovereignGroup};

// Public API, re-exported so an embedder (e.g. an app's HTTP/API crate) needs only this one crate to
// build a peer card, construct a message type, and inspect delivery status. These are also used
// internally below.
pub use iroh::{EndpointAddr, TransportAddr};
pub use msg_core::{AckCode, DeliveryStatus, Envelope, Id, MsgType, SignedReceipt};
pub use msg_directory::{
    BindingRecord, Directory, Ed25519Verifier, Hpi, PinStore, RotationOutcome, SigningKey,
    delegate, sign_receipt, verify_delegation, verify_receipt,
};
pub use msg_seal::LongTermKeyBundle;
pub use msg_seal::LongTermKeyBundle as RecipientBundle;

/// The grant `purpose` for ordinary clinical messages. Distinct purposes (e.g. research) derive
/// independent reader tags, independently revocable.
const PURPOSE: &str = "clinical-message";

/// How many times [`Station::send`] retries delivery while the recipient processes the grant.
const DELIVER_RETRIES: usize = 20;
const DELIVER_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Where a peer is reached: its iroh address plus the wire ALPN of its network.
#[derive(Debug, Clone)]
pub struct Peer {
    pub addr: EndpointAddr,
    pub alpn: Vec<u8>,
}

/// A prepared outbound message: the grant to hand the recipient, plus the routing envelope and
/// sealed payload to deliver.
pub struct Prepared {
    pub grant_bytes: Vec<u8>,
    pub envelope: Envelope,
    pub segment: Segment,
}

/// What can go wrong in the facade.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("seal: {0}")]
    Seal(#[from] msg_seal::SealError),
    #[error("net: {0}")]
    Net(#[from] msg_net::NetError),
    #[error("grant-package codec: {0}")]
    Codec(String),
    #[error(
        "org identity for facility {hpi} does not match the pinned key (possible key swap — refusing to send)"
    )]
    IdentityConflict { hpi: String },
    #[error(
        "peer card for facility {hpi} is not delegated by its org key (seal bundle not authorised)"
    )]
    BadDelegation { hpi: String },
    #[error("directory trust: {0}")]
    Trust(String),
    #[error("persist: {0}")]
    Persist(String),
}

/// Everything a sender needs to address a recipient facility: its HPI, its long-term **org**
/// identity (ed25519, what the sender pins), the current **seal bundle** to encrypt toward, the
/// org's **delegation** of that bundle, and where it is reachable now ([`Peer`]). The org key is
/// pinned; the seal bundle and address may change freely as long as a valid delegation vouches
/// for the bundle (`docs/design.md` §3). Built from a peer card the sender resolves.
#[derive(Debug, Clone)]
pub struct Recipient {
    pub hpi: Hpi,
    pub org_pubkey: [u8; 32],
    pub bundle: LongTermKeyBundle,
    pub delegation: Vec<u8>,
    pub peer: Peer,
}

/// The grant handshake payload, carried opaquely in `msg-net`'s `Grant`. The recipient derives
/// its own reader tag from `subject_bundle` (X25519 agreement is symmetric), so the tag is never
/// trusted from the wire — only the subject identity and the grant control message travel.
#[derive(Serialize, Deserialize)]
struct GrantPackage {
    subject: [u8; 32],
    subject_bundle: LongTermKeyBundle,
    grant: Message,
}

/// One PMS instance: it both sends and receives.
pub struct Station {
    node: Node<MemoryStore>,
    /// Owner group for outbound messages (we seal + grant under this).
    group: SovereignGroup,
    /// Our receiving identity — published so senders can grant to us.
    manager: KeyManagerState,
    bundle: LongTermKeyBundle,
    /// Groups we have joined as a reader, one per sender we've been granted by.
    joined: Vec<SovereignGroup>,
    /// Our long-term **org** signing identity (ed25519): the facility's stable key, what other
    /// stations pin for us. Our seal bundle + node address are delegated under it, so they can
    /// rotate without a pin conflict (`docs/design.md` §3).
    org: SigningKey,
    /// Pin-on-first-use store for recipient facilities' org keys (the identity-binding half of
    /// discovery). Gates [`send_to`](Self::send_to) against a swapped org key.
    pins: PinStore,
    /// Cache of accepted signed binding records, driving pin advances on org-key rotation.
    directory: Directory,
    /// Our iroh node secret, kept so it can be persisted — a restored station is the *same peer*
    /// (same node id for addressing, carrier filing, and collection).
    node_secret: [u8; 32],
    /// Where this station's durable identity lives, if it was opened with [`Station::open`]. When
    /// set, identity-changing operations snapshot to it; `None` = ephemeral (tests, one-shot).
    state_path: Option<PathBuf>,
}

/// The durable identity of a [`Station`] (CBOR on disk, `station.cbor`). This is identity + trust
/// state only; received mail persists separately in `inbox.cbor` beside it (see `msg-net`).
#[derive(Serialize, Deserialize)]
struct PersistedStation {
    node_secret: [u8; 32],
    /// The org signing key seed — our stable facility identity across restarts.
    org_seed: [u8; 32],
    /// Owner group (our sealing identity + the grants we have issued).
    group: Vec<u8>,
    /// Receiving identity: senders grant to this published bundle, so it must be stable.
    manager: KeyManagerState,
    bundle: LongTermKeyBundle,
    /// Pin-on-first-use decisions, so a key swap is still caught after a restart.
    pins: PinStore,
    /// Reader groups we have joined, so mail re-delivered after a restart still opens.
    joined: Vec<Vec<u8>>,
}

impl Station {
    /// Spawn a station: one persistent endpoint, an outbound owner group, and a receiving
    /// key identity. `local_only` turns off n0 discovery/relays (direct-address, for a local
    /// demo or tests).
    pub async fn new(local_only: bool) -> Result<Self, ClientError> {
        let (group, manager, bundle) = Self::fresh_identities()?;
        Self::with_parts(
            SecretKey::generate(),
            Self::fresh_org(),
            group,
            manager,
            bundle,
            Vec::new(),
            PinStore::new(),
            local_only,
            None,
            None,
        )
        .await
    }

    /// Open a station whose identity persists under `dir`: load it if `dir` already holds one,
    /// otherwise mint a fresh identity and write it. A reopened station is the **same peer** —
    /// same node id, same published bundle, same pins — so grants it issued and received stay
    /// valid across a restart, and its received mail (envelope + sealed segment) is reloaded from
    /// `inbox.cbor` so [`open_inbox`](Self::open_inbox) still returns it. `local_only` matches
    /// [`new`](Self::new).
    pub async fn open(dir: impl AsRef<Path>, local_only: bool) -> Result<Self, ClientError> {
        let dir = dir.as_ref();
        let path = dir.join("station.cbor");
        if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|e| ClientError::Persist(e.to_string()))?;
            Self::restore(&bytes, path, local_only).await
        } else {
            std::fs::create_dir_all(dir).map_err(|e| ClientError::Persist(e.to_string()))?;
            let (group, manager, bundle) = Self::fresh_identities()?;
            let station = Self::with_parts(
                SecretKey::generate(),
                Self::fresh_org(),
                group,
                manager,
                bundle,
                Vec::new(),
                PinStore::new(),
                local_only,
                Some(path),
                Some(dir.join("inbox.cbor")),
            )
            .await?;
            station.persist()?;
            Ok(station)
        }
    }

    /// Mint a fresh org signing identity. Seeded from a fresh iroh secret's bytes, so no extra
    /// RNG dependency — both are ed25519 key material.
    fn fresh_org() -> SigningKey {
        SigningKey::from_bytes(&SecretKey::generate().to_bytes())
    }

    /// Mint a fresh outbound owner group and a receiving identity (the bundle we publish).
    fn fresh_identities()
    -> Result<(SovereignGroup, KeyManagerState, LongTermKeyBundle), ClientError> {
        let g_rng = Rng::default();
        let (g_manager, _g_bundle) = SovereignGroup::new_identity(&g_rng)?;
        let owner_tag: [u8; 32] = g_rng
            .random_array()
            .map_err(|e| ClientError::Codec(e.to_string()))?;
        let group = SovereignGroup::create(msg_seal::ReaderTag(owner_tag), g_manager, g_rng)?;
        let r_rng = Rng::default();
        let (manager, bundle) = SovereignGroup::new_identity(&r_rng)?;
        Ok((group, manager, bundle))
    }

    /// Spawn the node from a given secret and assemble a station. Re-registers each joined
    /// group's reader tag so segments re-delivered after a restart are still accepted.
    #[allow(clippy::too_many_arguments)]
    async fn with_parts(
        secret: SecretKey,
        org: SigningKey,
        group: SovereignGroup,
        manager: KeyManagerState,
        bundle: LongTermKeyBundle,
        joined: Vec<SovereignGroup>,
        pins: PinStore,
        local_only: bool,
        state_path: Option<PathBuf>,
        inbox_path: Option<PathBuf>,
    ) -> Result<Self, ClientError> {
        let node_secret = secret.to_bytes();
        // A persistent station (opened under a dir) keeps a durable received inbox beside its
        // identity; an ephemeral one (`new`) holds it in memory only.
        let node = match inbox_path {
            Some(path) => {
                Node::spawn_on_persistent(
                    MemoryStore::new(),
                    secret,
                    &msg_net::default_network(),
                    local_only,
                    None,
                    Some(path),
                )
                .await?
            }
            None => Node::spawn(MemoryStore::new(), secret, local_only).await?,
        };
        for g in &joined {
            node.accept_for(g.id().into());
        }
        Ok(Self {
            node,
            group,
            manager,
            bundle,
            joined,
            org,
            pins,
            directory: Directory::new(),
            node_secret,
            state_path,
        })
    }

    /// Restore a station previously written by [`persist`](Self::persist).
    async fn restore(bytes: &[u8], path: PathBuf, local_only: bool) -> Result<Self, ClientError> {
        let p: PersistedStation = p2panda_core::cbor::decode_cbor(bytes)
            .map_err(|e| ClientError::Persist(e.to_string()))?;
        let group = SovereignGroup::load(&p.group)?;
        let mut joined = Vec::with_capacity(p.joined.len());
        for g in &p.joined {
            joined.push(SovereignGroup::load(g)?);
        }
        // The durable inbox lives beside station.cbor, so a reopened station reloads its mail.
        let inbox_path = path.parent().map(|d| d.join("inbox.cbor"));
        Self::with_parts(
            SecretKey::from_bytes(&p.node_secret),
            SigningKey::from_bytes(&p.org_seed),
            group,
            p.manager,
            p.bundle,
            joined,
            p.pins,
            local_only,
            Some(path),
            inbox_path,
        )
        .await
    }

    /// Snapshot this station's durable identity to disk (atomic temp-write-then-rename). A no-op
    /// for an ephemeral station (one opened with [`new`](Self::new)). Called automatically at the
    /// points that change persisted state (a send, a pin, a joined group).
    pub fn persist(&self) -> Result<(), ClientError> {
        let Some(path) = &self.state_path else {
            return Ok(());
        };
        let mut joined = Vec::with_capacity(self.joined.len());
        for g in &self.joined {
            joined.push(g.to_bytes()?);
        }
        let snapshot = PersistedStation {
            node_secret: self.node_secret,
            org_seed: self.org.to_bytes(),
            group: self.group.to_bytes()?,
            manager: self.manager.clone(),
            bundle: self.bundle.clone(),
            pins: self.pins.clone(),
            joined,
        };
        let bytes = p2panda_core::cbor::encode_cbor(&snapshot)
            .map_err(|e| ClientError::Persist(e.to_string()))?;
        let tmp = path.with_extension("cbor.tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| ClientError::Persist(e.to_string()))?;
        std::fs::rename(&tmp, path).map_err(|e| ClientError::Persist(e.to_string()))?;
        Ok(())
    }

    /// This station's seal-bundle fingerprint — the X25519 identity key of its published bundle.
    /// The thing a sender actually encrypts toward; delegated under the org key via
    /// [`delegation`](Self::delegation).
    #[must_use]
    pub fn identity(&self) -> [u8; 32] {
        msg_seal::bundle_identity(&self.bundle)
    }

    /// This station's long-term **org** public key (ed25519) — the stable facility identity a
    /// sender pins. Publish it in the peer card.
    #[must_use]
    pub fn org_pubkey(&self) -> [u8; 32] {
        self.org.verifying_key().to_bytes()
    }

    /// The org key's delegation of our current seal bundle: proof to a sender that this bundle
    /// (which may have rotated since they last saw us) really belongs to our pinned org identity.
    /// Publish it in the peer card alongside the bundle.
    #[must_use]
    pub fn delegation(&self) -> Vec<u8> {
        delegate(&self.org, &self.identity())
    }

    /// This station's reachable peer (hand out of band / via the directory).
    #[must_use]
    pub fn peer(&self) -> Peer {
        Peer {
            addr: self.node.addr(),
            alpn: self.node.alpn().to_vec(),
        }
    }

    /// The published key bundle a sender registers in order to grant to this station.
    #[must_use]
    pub fn bundle(&self) -> &LongTermKeyBundle {
        &self.bundle
    }

    #[must_use]
    pub fn node(&self) -> &Node<MemoryStore> {
        &self.node
    }

    /// Seal `payload` for a recipient and build the grant + envelope. Pure (no network).
    pub fn prepare(
        &mut self,
        recipient_bundle: &LongTermKeyBundle,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<Prepared, ClientError> {
        let reader_tag = self.group.reader_tag(recipient_bundle, PURPOSE)?;
        let grant = self.group.grant(reader_tag, recipient_bundle.clone())?;
        let package = GrantPackage {
            subject: self.group.id().0,
            subject_bundle: self.group.my_bundle()?,
            grant,
        };
        let grant_bytes = p2panda_core::cbor::encode_cbor(&package)
            .map_err(|e| ClientError::Codec(e.to_string()))?;
        let segment = self.group.seal(payload)?;
        let envelope = Envelope {
            message_id: Id(SegmentId::of(&segment).0),
            sender: PublicKey(self.group.id().0),
            recipients: vec![reader_tag.into()],
            msg_type,
            created_at: now_millis(),
            reply_to: None,
        };
        // The grant advanced the owner group's membership — persist the new state.
        self.persist()?;
        Ok(Prepared {
            grant_bytes,
            envelope,
            segment,
        })
    }

    /// Hand the recipient the grant so it can join the group and register its tag.
    pub async fn send_grant(&self, prepared: &Prepared, to: &Peer) -> Result<(), ClientError> {
        msg_net::send_grant(
            self.node.endpoint(),
            to.addr.clone(),
            &to.alpn,
            prepared.grant_bytes.clone(),
        )
        .await?;
        Ok(())
    }

    /// Deliver the sealed message directly, one attempt. `Some(id)` accepted, `None` refused
    /// (e.g. the recipient has not processed the grant yet).
    pub async fn deliver_once(
        &self,
        prepared: &Prepared,
        to: &Peer,
    ) -> Result<Option<SegmentId>, ClientError> {
        Ok(msg_net::deliver(
            self.node.endpoint(),
            to.addr.clone(),
            &to.alpn,
            &prepared.envelope,
            &prepared.segment,
        )
        .await?)
    }

    /// Send a message end to end: seal + grant, then deliver (retrying while the recipient
    /// processes the grant). Returns the message id and the resulting [`DeliveryStatus`].
    ///
    /// Carrier fallback (deposit with a carrier when the recipient stays unreachable →
    /// `Delivered(Carrier)`) is the next step; today a persistent refusal surfaces as `Failed`.
    pub async fn send(
        &mut self,
        recipient_bundle: &LongTermKeyBundle,
        to: &Peer,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<(Id, DeliveryStatus), ClientError> {
        let prepared = self.prepare(recipient_bundle, msg_type, payload)?;
        let id = prepared.envelope.message_id;
        self.send_grant(&prepared, to).await?;
        for _ in 0..DELIVER_RETRIES {
            if self.deliver_once(&prepared, to).await?.is_some() {
                return Ok((id, DeliveryStatus::Delivered(DeliveryPath::Direct)));
            }
            tokio::time::sleep(DELIVER_RETRY_DELAY).await;
        }
        Ok((id, DeliveryStatus::Failed))
    }

    /// Pin-on-first-use gate for a recipient facility: reconcile the resolved `bundle`'s org
    /// identity against what we have pinned for `hpi`. Genesis / Unchanged / Rotated are
    /// returned for the caller to log; a [`RotationOutcome::Conflict`] — a known facility whose
    /// identity key changed — is refused as [`ClientError::IdentityConflict`] so mail is never
    /// sealed to a swapped recipient. Pin-only mode: with no rotation proof, any identity change
    /// for a known facility is a conflict (the signed `msg-directory` sync is what proves a
    /// legitimate rotation; see `docs/design.md` §3).
    pub fn check_recipient(&mut self, r: &Recipient) -> Result<RotationOutcome, ClientError> {
        // The seal bundle must be delegated by the org key the record presents — otherwise the
        // bundle is not authorised to act for this facility, whatever the pin says.
        verify_delegation(
            &PublicKey(r.org_pubkey),
            &msg_seal::bundle_identity(&r.bundle),
            &r.delegation,
        )
        .map_err(|_| ClientError::BadDelegation {
            hpi: r.hpi.0.clone(),
        })?;
        // Pin-on-first-use on the ORG key (not the seal bundle): the seal key may rotate freely
        // under a stable org key. A changed org key with no signed rotation (`apply_binding`) is a
        // conflict; apply a signed `BindingRecord` first to advance the pin legitimately.
        match self
            .pins
            .reconcile_key(&r.hpi, PublicKey(r.org_pubkey), false)
        {
            RotationOutcome::Conflict => Err(ClientError::IdentityConflict {
                hpi: r.hpi.0.clone(),
            }),
            RotationOutcome::Unchanged => Ok(RotationOutcome::Unchanged),
            outcome => {
                self.persist()?;
                Ok(outcome)
            }
        }
    }

    /// Apply a signed directory [`BindingRecord`] to advance the pin for a facility — the way a
    /// legitimate org-key rotation is accepted (the new key co-signed by the old). Verifies the
    /// record and reconciles it against the pin; a [`RotationOutcome::Rotated`] moves the pin to
    /// the new org key so the next peer card delegated by it verifies cleanly.
    pub fn apply_binding(&mut self, record: BindingRecord) -> Result<RotationOutcome, ClientError> {
        let outcome = self
            .directory
            .accept(record, &Ed25519Verifier, &mut self.pins)
            .map_err(|e| ClientError::Trust(e.to_string()))?;
        self.persist()?;
        Ok(outcome)
    }

    /// The org identity currently pinned for a facility, if we have ever resolved it.
    #[must_use]
    pub fn pinned(&self, hpi: &Hpi) -> Option<[u8; 32]> {
        self.pins.pinned(hpi).map(|k| k.0)
    }

    /// Directory-routed send: address the recipient by its [`Recipient`] card. Pin-on-first-use
    /// on the org key + delegation check ([`check_recipient`](Self::check_recipient)) gate the
    /// resolved identity, then the message is sent directly to the card's address.
    pub async fn send_to(
        &mut self,
        r: &Recipient,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<(Id, DeliveryStatus), ClientError> {
        self.check_recipient(r)?;
        self.send(&r.bundle, &r.peer, msg_type, payload).await
    }

    /// Directory-routed send with carrier fallback: gate the card, then
    /// [`send_or_carry`](Self::send_or_carry) so an offline recipient still receives it.
    pub async fn send_to_or_carry(
        &mut self,
        r: &Recipient,
        carrier: &Peer,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<(Id, DeliveryStatus), ClientError> {
        self.check_recipient(r)?;
        self.send_or_carry(&r.bundle, &r.peer, carrier, msg_type, payload)
            .await
    }

    /// Join the group described by one grant package: derive our own reader tag from the
    /// sender's bundle (never trusting one off the wire), join, and register the tag so the
    /// sender's `Deliver` is accepted.
    fn join_from_grant(&mut self, bytes: &[u8]) -> Result<(), ClientError> {
        let package: GrantPackage = p2panda_core::cbor::decode_cbor(bytes)
            .map_err(|e| ClientError::Codec(e.to_string()))?;
        let reader_tag =
            SovereignGroup::derive_reader_tag(&self.manager, &package.subject_bundle, PURPOSE)?;
        let group = SovereignGroup::join(
            reader_tag,
            self.manager.clone(),
            msg_seal::ReaderTag(package.subject),
            package.subject_bundle,
            &package.grant,
            Rng::default(),
        )?;
        self.node.accept_for(reader_tag.into());
        self.joined.push(group);
        // A newly joined reader group is durable identity — persist it.
        self.persist()?;
        Ok(())
    }

    /// Process grants received directly since last time. Returns how many were newly processed.
    /// Call on a receive loop.
    pub fn process_grants(&mut self) -> Result<usize, ClientError> {
        let mut processed = 0;
        for bytes in self.node.take_grants() {
            self.join_from_grant(&bytes)?;
            processed += 1;
        }
        Ok(processed)
    }

    /// This station's node id — the key a carrier files store-and-forward mail under.
    #[must_use]
    pub fn node_id(&self) -> [u8; 32] {
        self.node.node_id()
    }

    /// Open the mail delivered to this station: for each received envelope, fetch its segment
    /// and open it under whichever joined group holds the secret. `(envelope, plaintext)`.
    #[must_use]
    pub fn open_inbox(&self) -> Vec<(Envelope, Vec<u8>)> {
        let mut out = Vec::new();
        for envelope in self.node.inbox() {
            let Some(segment) = self.node.fetch_local(SegmentId(envelope.message_id.0)) else {
                continue;
            };
            for group in &self.joined {
                if let Ok(plaintext) = group.open(&segment) {
                    out.push((envelope, plaintext));
                    break;
                }
            }
        }
        out
    }

    /// Store-and-forward: deposit a sealed message with a `carrier` for an offline recipient
    /// node (HealthLink's "recipient need not be online"). The recipient later [`collect`]s it.
    /// Returns `Delivered(Carrier)` when the carrier accepted it.
    pub async fn send_via_carrier(
        &mut self,
        recipient_bundle: &LongTermKeyBundle,
        recipient_node: [u8; 32],
        carrier: &Peer,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<(Id, DeliveryStatus), ClientError> {
        let prepared = self.prepare(recipient_bundle, msg_type, payload)?;
        let id = prepared.envelope.message_id;
        let accepted = msg_net::deposit(
            self.node.endpoint(),
            carrier.addr.clone(),
            &carrier.alpn,
            recipient_node,
            prepared.grant_bytes,
            &prepared.envelope,
            &prepared.segment,
        )
        .await?;
        Ok((
            id,
            if accepted {
                DeliveryStatus::Delivered(DeliveryPath::Carrier)
            } else {
                DeliveryStatus::Failed
            },
        ))
    }

    /// Try direct delivery, falling back to a `carrier` if the recipient is unreachable or not
    /// yet accepting. Returns `Delivered(Direct)`, `Delivered(Carrier)`, or `Failed`.
    pub async fn send_or_carry(
        &mut self,
        recipient_bundle: &LongTermKeyBundle,
        recipient: &Peer,
        carrier: &Peer,
        msg_type: MsgType,
        payload: &[u8],
    ) -> Result<(Id, DeliveryStatus), ClientError> {
        let prepared = self.prepare(recipient_bundle, msg_type, payload)?;
        let id = prepared.envelope.message_id;
        // Direct first: a few quick attempts while the recipient processes the grant.
        if self.send_grant(&prepared, recipient).await.is_ok() {
            for _ in 0..5 {
                if self.deliver_once(&prepared, recipient).await?.is_some() {
                    return Ok((id, DeliveryStatus::Delivered(DeliveryPath::Direct)));
                }
                tokio::time::sleep(DELIVER_RETRY_DELAY).await;
            }
        }
        // Fallback: leave it with the carrier for the recipient to collect later.
        let accepted = msg_net::deposit(
            self.node.endpoint(),
            carrier.addr.clone(),
            &carrier.alpn,
            *recipient.addr.id.as_bytes(),
            prepared.grant_bytes,
            &prepared.envelope,
            &prepared.segment,
        )
        .await?;
        Ok((
            id,
            if accepted {
                DeliveryStatus::Delivered(DeliveryPath::Carrier)
            } else {
                DeliveryStatus::Failed
            },
        ))
    }

    /// Collect store-and-forward mail held for us by a `carrier`: join each grant and accept
    /// each segment as if delivered, so [`open_inbox`](Self::open_inbox) returns it. Returns how
    /// many bundles were collected. A recipient runs this on reconnect.
    pub async fn collect(&mut self, carrier: &Peer) -> Result<usize, ClientError> {
        let mail = msg_net::collect_mail(
            self.node.endpoint(),
            carrier.addr.clone(),
            &carrier.alpn,
            self.node.node_id(),
        )
        .await?;
        let collected = mail.len();
        for bundle in mail {
            self.join_from_grant(&bundle.grant)?;
            self.node.accept_delivery(bundle.envelope, bundle.segment);
        }
        Ok(collected)
    }

    /// Enable carrier mode: this station will hold `Deposit`ed mail for other nodes.
    pub fn set_carrier(&self, enabled: bool) {
        self.node.set_ingest(enabled);
    }

    /// Acknowledge a message back to its sender with a **signed receipt**: we sign
    /// `(message_id, code)` under our org key, so the sender holds non-repudiable proof we
    /// acknowledged it — the replacement for a broker's `MessagesLodged` status.
    pub async fn ack(&self, to: &Peer, message_id: Id, code: AckCode) -> Result<(), ClientError> {
        let receipt = SignedReceipt {
            message_id,
            code,
            signer: self.org_pubkey(),
            sig: sign_receipt(&self.org, &message_id.0, code.as_u8()),
        };
        msg_net::ack(self.node.endpoint(), to.addr.clone(), &to.alpn, receipt).await?;
        Ok(())
    }

    /// Signed delivery receipts recorded against messages we sent (unverified — see
    /// [`verified_receipt`](Self::verified_receipt)).
    #[must_use]
    pub fn receipts(&self) -> Vec<SignedReceipt> {
        self.node.acks()
    }

    /// The acknowledged code for `message_id`, **only if** a stored receipt for it verifies under
    /// `expected_org` — the org key we pinned for that recipient. This is the proof a sender
    /// checks: a receipt signed by anyone other than the expected recipient is ignored.
    #[must_use]
    pub fn verified_receipt(&self, message_id: Id, expected_org: [u8; 32]) -> Option<AckCode> {
        self.node.acks().into_iter().find_map(|r| {
            let ok = r.message_id == message_id
                && r.signer == expected_org
                && verify_receipt(
                    &PublicKey(expected_org),
                    &message_id.0,
                    r.code.as_u8(),
                    &r.sig,
                )
                .is_ok();
            ok.then_some(r.code)
        })
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

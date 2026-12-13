//! `msg-net` — direct peer-to-peer transport (Plane 1) + carrier serving (Plane 2).
//!
//! The sender dials the recipient's endpoint by public key over iroh QUIC and delivers; one
//! message per bi-stream ("the stream is the frame"). A carrier serves/accepts the same
//! protocol for offline recipients. The transport adapts a fetch-pull model (`Get`/`Has`/`Put`)
//! to push-deliver (`Deliver`/`Ack`/`Has`/`Get`).
//!
//! Invariants carried from the siblings (see `docs/design.md` §3, §7):
//!   - ONE persistent endpoint/identity per peer — never a throwaway endpoint per send.
//!   - ALPN is mixed: on-wire ALPN = `Hash(ALPN ‖ network_id)`, so two networks are mutually
//!     unreachable and a plain-string dial is refused (indistinguishable from an absent peer).
//!   - every delivered/collected segment is integrity-checked (bytes must hash to the id).
//!   - carrier ingest is gated OFF by default — a write is a DoS surface.
//!   - a store/lock error becomes a well-formed negative answer, never a dropped stream.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iroh::endpoint::{Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

use msg_core::store::CarrierStore;
use msg_core::{Envelope, PublicKey, Segment, SegmentId, SignedReceipt};

/// The largest message in either direction. A `Deliver` carries a whole sealed segment.
/// Generous for a clinical record, still bounded against a hostile peer. Large payloads
/// should chunk below this rather than raise it (see `docs/design.md` §5.3).
const MAX_MESSAGE: usize = 64 * 1024 * 1024;

/// Base protocol id. The on-wire ALPN is `Hash(ALPN ‖ network_id)` (see [`wire_alpn`]); bump
/// this only when a silent decode failure would break a working flow.
pub const ALPN: &[u8] = b"msg/1";

/// A network namespace id — 32 bytes derived from a human name.
pub type NetworkId = [u8; 32];

/// The namespace of a named `msg` network. Separate names are mutually unreachable, which
/// keeps a test's throwaway network off any real one (evo/diaswarm pattern).
#[must_use]
pub fn network_id(name: &str) -> NetworkId {
    *Hash::digest(format!("msg/net/1/{name}").as_bytes()).as_bytes()
}

/// The one default network.
#[must_use]
pub fn default_network() -> NetworkId {
    network_id("")
}

/// The ALPN actually spoken on the wire inside a network: `Hash(ALPN ‖ network_id)`.
#[must_use]
pub fn wire_alpn(network: &NetworkId) -> Vec<u8> {
    Hash::digest([ALPN, &network[..]].concat())
        .as_bytes()
        .to_vec()
}

/// A message pushed to a peer: the routing header plus the sealed payload. Boxed into
/// [`Request::Deliver`] so the common small requests (`Has`/`Get`/`Ack`) stay cheap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub envelope: Envelope,
    pub segment: Segment,
}

/// A store-and-forward bundle left with a carrier for an offline recipient: the grant (opaque
/// CBOR, so the recipient can join), the routing envelope, and the sealed segment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deposited {
    pub grant: Vec<u8>,
    pub envelope: Envelope,
    pub segment: Segment,
}

/// A request opened on a fresh QUIC bi-stream. One request per stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Push a message to this peer (direct delivery, or deposit with a carrier).
    Deliver(Box<Delivery>),
    /// Hand a grant control message to the recipient so it can join the sender's group and
    /// derive the secret that opens the message. Carried opaquely (CBOR of a seal `Message`) —
    /// the transport never interprets it, keeping `msg-net` independent of `msg-seal`.
    Grant { control: Vec<u8> },
    /// Acknowledge a previously delivered message with a signed, non-repudiable receipt (the
    /// recipient's signature over `message_id` + code under its org key).
    Ack { receipt: SignedReceipt },
    /// Does this peer hold the given sealed segment? (carrier query)
    Has { id: SegmentId },
    /// Fetch a sealed segment by content id. (carrier collection)
    Get { id: SegmentId },
    /// Leave a store-and-forward bundle with this carrier for an offline recipient node
    /// (keyed by the recipient's node id). Gated by carrier ingest.
    Deposit {
        recipient: [u8; 32],
        mail: Box<Deposited>,
    },
    /// Collect (and clear) everything a carrier holds for a recipient node id.
    Collect { recipient: [u8; 32] },
}

/// The reply written back on the same stream before `finish()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    /// `Deliver` accepted; the id the peer now holds.
    Accepted { id: SegmentId },
    /// `Deliver` refused (ingest gated off, or store error).
    Refused,
    /// `Grant` recorded for the recipient to process.
    GrantRecorded,
    /// `Ack` recorded.
    AckRecorded,
    /// `Has` result.
    Held(bool),
    /// `Get` result — `None` when absent.
    Segment(Option<Segment>),
    /// `Deposit` accepted into the carrier mailbox.
    Deposited,
    /// `Collect` result — everything held for the recipient (now cleared).
    Mail(Vec<Deposited>),
}

/// Transport errors. No `iroh`/`p2panda` types leak through this surface.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("connect to peer: {0}")]
    Connect(String),
    #[error("stream i/o: {0}")]
    Io(String),
    #[error("codec: {0}")]
    Codec(String),
    #[error("integrity check failed: peer returned a segment/id that did not match the request")]
    Integrity,
}

/// Where a peer can be reached. Carried by the directory/discovery layer; converted to an
/// `iroh::EndpointAddr` before dialling. (The iroh client fns below take `EndpointAddr`
/// directly; this is the serializable, directory-friendly form.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerAddr {
    pub key: PublicKey,
    /// Direct socket addrs and/or a relay url — seed hints for iroh discovery.
    pub hints: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------------------------

/// Serves the `msg` protocol out of a [`CarrierStore`], recording delivered envelopes and acks.
///
/// Holds the store behind `Arc<Mutex<_>>` shared with its [`Node`]. Answering is synchronous;
/// the lock is never held across an `await`.
pub struct MsgServer<S> {
    store: Arc<Mutex<S>>,
    inbox: Arc<Mutex<Vec<Delivery>>>,
    /// Where received mail is durably held, if this node was opened with inbox persistence. When
    /// set, each accepted `Deliver` (and collected carrier mail) writes the whole inbox through
    /// (atomic temp-write-then-rename) so received mail survives a restart; `None` = in-memory
    /// (tests, a carrier that only forwards). Mirrors `mailbox_path`.
    inbox_path: Option<PathBuf>,
    grants: Arc<Mutex<Vec<Vec<u8>>>>,
    acks: Arc<Mutex<Vec<SignedReceipt>>>,
    /// Carrier mailbox: store-and-forward bundles held for an offline recipient, keyed by the
    /// recipient's node id. Gated by `ingest` (carrier role). Drained on `Collect`.
    mailbox: Arc<Mutex<HashMap<[u8; 32], Vec<Deposited>>>>,
    /// Where the mailbox is durably held, if this carrier was spawned with persistence. When set,
    /// every `Deposit`/`Collect` writes the whole mailbox through (atomic temp-write-then-rename)
    /// so held mail survives a restart; `None` = in-memory only (recipients, tests).
    mailbox_path: Option<PathBuf>,
    /// Whether this peer accepts `Deliver`/`Deposit` as a **carrier** (anyone's mail). Off by
    /// default — a write is a DoS surface. A recipient does not need this to receive its own mail.
    ingest: Arc<AtomicBool>,
    /// Reader tags this node is a **recipient** for. A `Deliver` addressed to one is accepted
    /// even with carrier ingest off — that is how a clinic receives mail sent to it.
    recipients: Arc<Mutex<HashSet<[u8; 32]>>>,
}

// Manual Clone/Debug so neither bound leaks onto `S`.
impl<S> Clone for MsgServer<S> {
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            inbox: self.inbox.clone(),
            inbox_path: self.inbox_path.clone(),
            grants: self.grants.clone(),
            acks: self.acks.clone(),
            mailbox: self.mailbox.clone(),
            mailbox_path: self.mailbox_path.clone(),
            ingest: self.ingest.clone(),
            recipients: self.recipients.clone(),
        }
    }
}

impl<S> std::fmt::Debug for MsgServer<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MsgServer").finish_non_exhaustive()
    }
}

impl<S: CarrierStore + Send + 'static> MsgServer<S> {
    /// Build the reply to one request. Pure and synchronous; a malformed request or a poisoned
    /// lock yields a well-formed negative answer rather than dropping the stream. `remote` is the
    /// authenticated identity of the dialing peer (its iroh public key, proven by the QUIC/TLS
    /// handshake) — used to authorise `Collect`.
    fn answer(&self, asked: &[u8], remote: [u8; 32]) -> Vec<u8> {
        let reply = match serde_json::from_slice::<Request>(asked) {
            Ok(Request::Deliver(delivery)) => {
                // Integrity: the id we accept is the segment's own content id.
                let expected = SegmentId::of(&delivery.segment);
                // Accept if we're a carrier (ingest open) OR the message is addressed to a
                // reader tag we are a recipient for.
                let addressed_to_me = self
                    .recipients
                    .lock()
                    .map(|r| {
                        delivery
                            .envelope
                            .recipients
                            .iter()
                            .any(|t| r.contains(&t.0))
                    })
                    .unwrap_or(false);
                let accepted = if self.ingest.load(Ordering::Relaxed) || addressed_to_me {
                    let stored = match self.store.lock() {
                        Ok(mut s) => {
                            matches!(s.put(delivery.segment.clone()), Ok(id) if id == expected)
                        }
                        Err(_) => false,
                    };
                    // Only confirm receipt once the mail is also recorded in the inbox — and, when
                    // persistence is on, durably — so a node never acks something a restart loses.
                    if stored && record_inbox(&self.inbox, &self.inbox_path, delivery.as_ref()) {
                        Some(expected)
                    } else {
                        None
                    }
                } else {
                    None
                };
                match accepted {
                    Some(id) => Response::Accepted { id },
                    None => Response::Refused,
                }
            }
            Ok(Request::Grant { control }) => {
                if let Ok(mut grants) = self.grants.lock() {
                    grants.push(control);
                }
                Response::GrantRecorded
            }
            Ok(Request::Ack { receipt }) => {
                // The transport stores the signed receipt verbatim; the sender verifies it
                // against the org key it pinned for the recipient (msg-client).
                if let Ok(mut acks) = self.acks.lock() {
                    acks.push(receipt);
                }
                Response::AckRecorded
            }
            Ok(Request::Has { id }) => {
                let held = self
                    .store
                    .lock()
                    .map(|s| s.has(id).unwrap_or(false))
                    .unwrap_or(false);
                Response::Held(held)
            }
            Ok(Request::Get { id }) => {
                let seg = match self.store.lock() {
                    Ok(s) => s.get(id).unwrap_or(None),
                    Err(_) => None,
                };
                Response::Segment(seg)
            }
            Ok(Request::Deposit { recipient, mail }) => {
                // Carrier role: hold the bundle for an offline recipient. Gated by ingest, and
                // only accepted once it is durably held (if persistence is on).
                if self.ingest.load(Ordering::Relaxed) && self.deposit_mail(recipient, *mail) {
                    Response::Deposited
                } else {
                    Response::Refused
                }
            }
            Ok(Request::Collect { recipient }) => {
                // Collection auth: only the authenticated owner of `recipient` — the iroh
                // identity the handshake proved on this connection — may drain its mail. Anyone
                // else gets an empty answer, indistinguishable from "no mail", so the carrier
                // neither serves nor reveals a stranger's store-and-forward queue.
                if recipient == remote {
                    Response::Mail(self.collect_mail(recipient))
                } else {
                    Response::Mail(Vec::new())
                }
            }
            // Unreadable request → a refusal.
            Err(_) => Response::Refused,
        };
        serde_json::to_vec(&reply).unwrap_or_default()
    }

    /// Push a bundle into the mailbox for `recipient`. When persistence is on, the whole mailbox
    /// is written through atomically before we report success; a failed write rolls back the
    /// in-memory push and returns `false`, so we never ack mail we could not durably hold.
    fn deposit_mail(&self, recipient: [u8; 32], mail: Deposited) -> bool {
        let Ok(mut m) = self.mailbox.lock() else {
            return false;
        };
        m.entry(recipient).or_default().push(mail);
        if let Some(path) = &self.mailbox_path
            && !write_mailbox(path, &m)
        {
            if let Some(v) = m.get_mut(&recipient) {
                v.pop();
            }
            return false;
        }
        true
    }

    /// Remove and return everything held for `recipient`, persisting the cleared state. If the
    /// persist fails the mail still returns, so on a restart it reappears — at-least-once, and
    /// the recipient dedups by message id.
    fn collect_mail(&self, recipient: [u8; 32]) -> Vec<Deposited> {
        let Ok(mut m) = self.mailbox.lock() else {
            return Vec::new();
        };
        let held = m.remove(&recipient).unwrap_or_default();
        if !held.is_empty()
            && let Some(path) = &self.mailbox_path
        {
            let _ = write_mailbox(path, &m);
        }
        held
    }
}

/// Append a received delivery to the inbox and, when persistence is on, write the whole inbox
/// through atomically before confirming. A failed persist rolls back the push and returns
/// `false`, so a node never acks mail it could not durably hold. Mirrors [`deposit_mail`].
fn record_inbox(
    inbox: &Arc<Mutex<Vec<Delivery>>>,
    path: &Option<PathBuf>,
    delivery: &Delivery,
) -> bool {
    let Ok(mut inbox) = inbox.lock() else {
        return false;
    };
    inbox.push(delivery.clone());
    if let Some(path) = path
        && !write_inbox(path, &inbox)
    {
        inbox.pop();
        return false;
    }
    true
}

/// Load a persisted inbox (CBOR list of received `Delivery`s). A missing or unreadable file is an
/// empty inbox, so a first run and a wiped node both start clean.
fn read_inbox(path: &Path) -> Vec<Delivery> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    p2panda_core::cbor::decode_cbor(bytes.as_slice()).unwrap_or_default()
}

/// Write the whole inbox atomically (temp-write-then-rename). `true` on success.
fn write_inbox(path: &Path, inbox: &[Delivery]) -> bool {
    let items: Vec<&Delivery> = inbox.iter().collect();
    let Ok(bytes) = p2panda_core::cbor::encode_cbor(&items) else {
        return false;
    };
    let tmp = path.with_extension("inbox.tmp");
    if std::fs::write(&tmp, &bytes).is_err() {
        return false;
    }
    std::fs::rename(&tmp, path).is_ok()
}

/// Load a persisted mailbox (CBOR list of `(recipient, bundles)`); a missing or unreadable file
/// is an empty mailbox, so a first run and a wiped carrier both start clean.
fn read_mailbox(path: &Path) -> HashMap<[u8; 32], Vec<Deposited>> {
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let pairs: Vec<([u8; 32], Vec<Deposited>)> =
        p2panda_core::cbor::decode_cbor(bytes.as_slice()).unwrap_or_default();
    pairs.into_iter().collect()
}

/// Write the whole mailbox atomically (temp-write-then-rename). `true` on success.
fn write_mailbox(path: &Path, mailbox: &HashMap<[u8; 32], Vec<Deposited>>) -> bool {
    let pairs: Vec<(&[u8; 32], &Vec<Deposited>)> = mailbox.iter().collect();
    let Ok(bytes) = p2panda_core::cbor::encode_cbor(&pairs) else {
        return false;
    };
    let tmp = path.with_extension("mail.tmp");
    if std::fs::write(&tmp, &bytes).is_err() {
        return false;
    }
    std::fs::rename(&tmp, path).is_ok()
}

impl<S: CarrierStore + Send + 'static> ProtocolHandler for MsgServer<S> {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // The dialing peer's identity, proven by the QUIC/TLS handshake (its public key is in the
        // cert). Constant for the life of the connection; used to authorise `Collect`.
        let remote = *connection.remote_id().as_bytes();
        // One request per bi-stream, many streams per connection, until the peer goes away.
        loop {
            let Ok((mut send, mut recv)) = connection.accept_bi().await else {
                return Ok(());
            };
            let asked = recv
                .read_to_end(MAX_MESSAGE)
                .await
                .map_err(AcceptError::from_err)?;
            let reply = self.answer(&asked, remote);
            send.write_all(&reply)
                .await
                .map_err(AcceptError::from_err)?;
            send.finish().map_err(AcceptError::from_err)?;
        }
    }
}

/// A running node: an iroh endpoint serving the `msg` protocol on a network's ALPN.
pub struct Node<S: CarrierStore> {
    router: Router,
    store: Arc<Mutex<S>>,
    inbox: Arc<Mutex<Vec<Delivery>>>,
    /// Shared with the server; set when this node persists its received inbox (see
    /// [`Node::spawn_on_persistent`]). Used by [`accept_delivery`](Node::accept_delivery) to
    /// write collected carrier mail through to disk.
    inbox_path: Option<PathBuf>,
    grants: Arc<Mutex<Vec<Vec<u8>>>>,
    acks: Arc<Mutex<Vec<SignedReceipt>>>,
    alpn: Vec<u8>,
    ingest: Arc<AtomicBool>,
    recipients: Arc<Mutex<HashSet<[u8; 32]>>>,
    /// Shared with the server so the node can report how much store-and-forward mail is held.
    mailbox: Arc<Mutex<HashMap<[u8; 32], Vec<Deposited>>>>,
}

impl<S: CarrierStore + Send + 'static> Node<S> {
    /// Spawn a node on the default network.
    pub async fn spawn(store: S, secret: SecretKey, local_only: bool) -> Result<Self, NetError> {
        Self::spawn_on(store, secret, &default_network(), local_only).await
    }

    /// Spawn a node on a named network id, in-memory mailbox. `local_only` turns off n0
    /// discovery/relays so two endpoints on one machine find each other by direct address — the
    /// right thing for tests.
    pub async fn spawn_on(
        store: S,
        secret: SecretKey,
        network: &NetworkId,
        local_only: bool,
    ) -> Result<Self, NetError> {
        Self::spawn_on_with_mailbox(store, secret, network, local_only, None).await
    }

    /// Spawn a node whose carrier mailbox is durably held at `mailbox_path` (if given): held
    /// store-and-forward mail is loaded on start and written through on every deposit/collect, so
    /// a restarted carrier still holds what it was given. `None` keeps the mailbox in-memory.
    pub async fn spawn_on_with_mailbox(
        store: S,
        secret: SecretKey,
        network: &NetworkId,
        local_only: bool,
        mailbox_path: Option<PathBuf>,
    ) -> Result<Self, NetError> {
        Self::spawn_on_persistent(store, secret, network, local_only, mailbox_path, None).await
    }

    /// The fully persistent spawn: a durable carrier `mailbox_path` (held store-and-forward mail,
    /// as [`spawn_on_with_mailbox`](Self::spawn_on_with_mailbox)) **and** a durable `inbox_path`
    /// (the node's own received mail — envelope + sealed segment — reloaded on start and written
    /// through on every accepted `Deliver`/collected bundle). Either may be `None` for in-memory.
    pub async fn spawn_on_persistent(
        store: S,
        secret: SecretKey,
        network: &NetworkId,
        local_only: bool,
        mailbox_path: Option<PathBuf>,
        inbox_path: Option<PathBuf>,
    ) -> Result<Self, NetError> {
        let alpn = wire_alpn(network);
        let endpoint = bind_endpoint(Some(secret), local_only).await?;
        // Reload any persisted received mail, repopulating the segment store so `open_inbox`
        // (via `fetch_local`) still resolves each envelope's payload after a restart.
        let inbox_items = match &inbox_path {
            Some(path) => read_inbox(path),
            None => Vec::new(),
        };
        let mut store = store;
        for d in &inbox_items {
            let _ = store.put(d.segment.clone());
        }
        let store = Arc::new(Mutex::new(store));
        let inbox = Arc::new(Mutex::new(inbox_items));
        let grants = Arc::new(Mutex::new(Vec::new()));
        let acks = Arc::new(Mutex::new(Vec::new()));
        let ingest = Arc::new(AtomicBool::new(false));
        let recipients = Arc::new(Mutex::new(HashSet::new()));
        let mailbox_map = match &mailbox_path {
            Some(path) => read_mailbox(path),
            None => HashMap::new(),
        };
        let mailbox = Arc::new(Mutex::new(mailbox_map));
        let server = MsgServer {
            store: store.clone(),
            inbox: inbox.clone(),
            inbox_path: inbox_path.clone(),
            grants: grants.clone(),
            acks: acks.clone(),
            mailbox: mailbox.clone(),
            mailbox_path,
            ingest: ingest.clone(),
            recipients: recipients.clone(),
        };
        let router = Router::builder(endpoint)
            .accept(alpn.clone(), server)
            .spawn();
        Ok(Self {
            router,
            store,
            inbox,
            inbox_path,
            grants,
            acks,
            alpn,
            ingest,
            recipients,
            mailbox,
        })
    }

    /// The address a peer dials to reach this node.
    #[must_use]
    pub fn addr(&self) -> EndpointAddr {
        self.router.endpoint().addr()
    }

    /// This node's id (its public key bytes) — the key a carrier files store-and-forward mail
    /// under, and the key this node collects by.
    #[must_use]
    pub fn node_id(&self) -> [u8; 32] {
        *self.router.endpoint().addr().id.as_bytes()
    }

    /// Accept a message into this node directly (store the segment, record the envelope) — used
    /// when collecting store-and-forward mail from a carrier, as if it had been delivered.
    pub fn accept_delivery(&self, envelope: Envelope, segment: Segment) {
        if let Ok(mut s) = self.store.lock() {
            let _ = s.put(segment.clone());
        }
        record_inbox(
            &self.inbox,
            &self.inbox_path,
            &Delivery { envelope, segment },
        );
    }

    /// The wire ALPN this node serves on — what a dialer must use.
    #[must_use]
    pub fn alpn(&self) -> &[u8] {
        &self.alpn
    }

    /// This node's own endpoint, to dial out on rather than a throwaway one.
    #[must_use]
    pub fn endpoint(&self) -> &Endpoint {
        self.router.endpoint()
    }

    /// Hold a segment in-process so this node will serve it. Returns its content id.
    pub fn put(&self, segment: Segment) -> Result<SegmentId, NetError> {
        let mut s = self
            .store
            .lock()
            .map_err(|_| NetError::Io("store lock poisoned".into()))?;
        s.put(segment).map_err(|e| NetError::Io(e.to_string()))
    }

    /// How many distinct segments this node currently holds.
    #[must_use]
    pub fn held(&self) -> usize {
        self.store.lock().map(|s| s.len().unwrap_or(0)).unwrap_or(0)
    }

    /// How many store-and-forward bundles this carrier is holding across all recipients.
    #[must_use]
    pub fn mail_held(&self) -> usize {
        self.mailbox
            .lock()
            .map(|m| m.values().map(Vec::len).sum())
            .unwrap_or(0)
    }

    /// Envelopes delivered to this node so far (the inbox).
    #[must_use]
    pub fn inbox(&self) -> Vec<Envelope> {
        self.inbox
            .lock()
            .map(|i| i.iter().map(|d| d.envelope.clone()).collect())
            .unwrap_or_default()
    }

    /// Grant control messages delivered to this node (opaque CBOR; decode with `msg-seal`).
    #[must_use]
    pub fn grants(&self) -> Vec<Vec<u8>> {
        self.grants.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Take (drain) the grant control messages delivered so far, so each is processed once.
    #[must_use]
    pub fn take_grants(&self) -> Vec<Vec<u8>> {
        self.grants
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    /// Read a segment this node holds, by content id (opens its own received/stored mail).
    #[must_use]
    pub fn fetch_local(&self, id: SegmentId) -> Option<Segment> {
        self.store
            .lock()
            .ok()
            .and_then(|s| s.get(id).ok().flatten())
    }

    /// Signed delivery receipts recorded against messages this node sent. The sender verifies
    /// each against the org key it pinned for the recipient (see `msg-client`).
    #[must_use]
    pub fn acks(&self) -> Vec<SignedReceipt> {
        self.acks.lock().map(|a| a.clone()).unwrap_or_default()
    }

    /// Open or close carrier ingest: whether this node accepts `Deliver` for anyone. Off until
    /// called. A recipient does not need this — see [`accept_for`](Self::accept_for).
    pub fn set_ingest(&self, accept: bool) {
        self.ingest.store(accept, Ordering::Relaxed);
    }

    /// Register a reader tag this node is a recipient for. A `Deliver` addressed to it is then
    /// accepted even with carrier ingest off — the normal way a clinic receives its own mail.
    pub fn accept_for(&self, tag: msg_core::ReaderTag) {
        if let Ok(mut r) = self.recipients.lock() {
            r.insert(tag.0);
        }
    }

    /// Whether ingest is currently open.
    #[must_use]
    pub fn ingest_enabled(&self) -> bool {
        self.ingest.load(Ordering::Relaxed)
    }

    /// Stop serving and release the endpoint.
    pub async fn shutdown(self) -> Result<(), NetError> {
        self.router
            .shutdown()
            .await
            .map_err(|e| NetError::Io(e.to_string()))
    }
}

// ---------------------------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------------------------

/// Deliver a sealed message to a peer (Plane 1 direct, or Plane 2 deposit with a carrier).
/// Returns `Some(id)` when accepted, `None` when refused. Integrity-checked: an accepted id
/// must equal the segment's own content id, so a peer cannot claim to hold something else.
pub async fn deliver(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    envelope: &Envelope,
    segment: &Segment,
) -> Result<Option<SegmentId>, NetError> {
    let req = Request::Deliver(Box::new(Delivery {
        envelope: envelope.clone(),
        segment: segment.clone(),
    }));
    match exchange(endpoint, addr, alpn, &req).await? {
        Response::Accepted { id } => {
            if id == SegmentId::of(segment) {
                Ok(Some(id))
            } else {
                Err(NetError::Integrity)
            }
        }
        Response::Refused => Ok(None),
        _ => Err(NetError::Codec("unexpected response to Deliver".into())),
    }
}

/// Hand a grant control message to a peer so it can join the sender's group. `control` is the
/// opaque CBOR of a `msg-seal` `Message`; the transport does not interpret it.
pub async fn send_grant(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    control: Vec<u8>,
) -> Result<(), NetError> {
    match exchange(endpoint, addr, alpn, &Request::Grant { control }).await? {
        Response::GrantRecorded => Ok(()),
        _ => Err(NetError::Codec("unexpected response to Grant".into())),
    }
}

/// Leave a store-and-forward bundle with a carrier for an offline recipient node. Returns
/// `true` when accepted (the carrier has ingest open), `false` when refused.
pub async fn deposit(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    recipient: [u8; 32],
    grant: Vec<u8>,
    envelope: &Envelope,
    segment: &Segment,
) -> Result<bool, NetError> {
    let mail = Box::new(Deposited {
        grant,
        envelope: envelope.clone(),
        segment: segment.clone(),
    });
    match exchange(endpoint, addr, alpn, &Request::Deposit { recipient, mail }).await? {
        Response::Deposited => Ok(true),
        Response::Refused => Ok(false),
        _ => Err(NetError::Codec("unexpected response to Deposit".into())),
    }
}

/// Collect (and clear) everything a carrier holds for a recipient node id.
pub async fn collect_mail(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    recipient: [u8; 32],
) -> Result<Vec<Deposited>, NetError> {
    match exchange(endpoint, addr, alpn, &Request::Collect { recipient }).await? {
        Response::Mail(mail) => Ok(mail),
        _ => Err(NetError::Codec("unexpected response to Collect".into())),
    }
}

/// Collect a sealed segment by content id from a peer (a carrier). Integrity-checked: the
/// returned bytes must hash to the requested id.
pub async fn collect(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    id: SegmentId,
) -> Result<Option<Segment>, NetError> {
    match exchange(endpoint, addr, alpn, &Request::Get { id }).await? {
        Response::Segment(None) => Ok(None),
        Response::Segment(Some(seg)) => {
            if SegmentId::of(&seg) == id {
                Ok(Some(seg))
            } else {
                Err(NetError::Integrity)
            }
        }
        _ => Err(NetError::Codec("unexpected response to Get".into())),
    }
}

/// Ask whether a peer holds a segment, without transferring it.
pub async fn has(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    id: SegmentId,
) -> Result<bool, NetError> {
    match exchange(endpoint, addr, alpn, &Request::Has { id }).await? {
        Response::Held(b) => Ok(b),
        _ => Err(NetError::Codec("unexpected response to Has".into())),
    }
}

/// Acknowledge a delivered message back to its sender with a signed receipt (the non-repudiable
/// HL7-style application ack). The receipt is produced by the recipient's org key (`msg-client`).
pub async fn ack(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    receipt: SignedReceipt,
) -> Result<(), NetError> {
    match exchange(endpoint, addr, alpn, &Request::Ack { receipt }).await? {
        Response::AckRecorded => Ok(()),
        _ => Err(NetError::Codec("unexpected response to Ack".into())),
    }
}

/// Bind a throwaway client endpoint on a network, for a one-shot exchange (e.g. the CLI).
/// Prefer dialling on a long-lived [`Node::endpoint`] where one exists (one peer, one endpoint).
pub async fn bind_client(local_only: bool) -> Result<Endpoint, NetError> {
    bind_endpoint(None, local_only).await
}

/// One request/response exchange on its own bi-stream. The stream is the frame.
async fn exchange(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    req: &Request,
) -> Result<Response, NetError> {
    let conn = endpoint
        .connect(addr, alpn)
        .await
        .map_err(|e| NetError::Connect(e.to_string()))?;
    let reply = round_trip(&conn, req).await;
    conn.close(0u32.into(), b"done");
    let reply = reply?;
    serde_json::from_slice(&reply).map_err(|e| NetError::Codec(e.to_string()))
}

async fn round_trip(conn: &Connection, req: &Request) -> Result<Vec<u8>, NetError> {
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| NetError::Io(e.to_string()))?;
    let bytes = serde_json::to_vec(req).map_err(|e| NetError::Codec(e.to_string()))?;
    send.write_all(&bytes)
        .await
        .map_err(|e| NetError::Io(e.to_string()))?;
    send.finish().map_err(|e| NetError::Io(e.to_string()))?;
    recv.read_to_end(MAX_MESSAGE)
        .await
        .map_err(|e| NetError::Io(e.to_string()))
}

async fn bind_endpoint(secret: Option<SecretKey>, local_only: bool) -> Result<Endpoint, NetError> {
    let builder = if local_only {
        Endpoint::builder(presets::Minimal)
    } else {
        Endpoint::builder(presets::N0)
    };
    let builder = match secret {
        Some(key) => builder.secret_key(key),
        None => builder,
    };
    builder
        .bind()
        .await
        .map_err(|e| NetError::Connect(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrips_through_json() {
        let req = Request::Has {
            id: SegmentId([7; 32]),
        };
        let bytes = serde_json::to_vec(&req).unwrap_or_default();
        assert!(!bytes.is_empty(), "serialize should produce bytes");
        let back = serde_json::from_slice::<Request>(&bytes).ok();
        assert!(back.as_ref() == Some(&req), "request should round-trip");
    }

    #[test]
    fn wire_alpn_differs_per_network() {
        assert_ne!(wire_alpn(&network_id("a")), wire_alpn(&network_id("b")));
        assert_eq!(wire_alpn(&default_network()), wire_alpn(&network_id("")));
    }
}

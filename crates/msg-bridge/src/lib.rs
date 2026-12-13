//! `msg-bridge` — the HealthLink ↔ `msg` migration gateway (skeleton).
//!
//! The coexistence mechanism from `docs/design.md` §8 #3: during cutover not every clinic is on
//! `msg` yet, so a gateway peer speaks the **legacy** broker on one side (SOAP HMS-Online or a
//! `C:\HLINK` file-drop — see `docs/healthlink-reference.md`) and `msg` on the other, translating
//! between them. This crate is the **architecture, not the legacy adapters**: the legacy side is
//! reference-only and left as trait seams until its mechanics are sourced from a non-evo spec.
//!
//! What is real here: the translation (the HL7 message-type 4-tuple maps 1:1 onto [`MsgType`], so
//! only the *identity/addressing* plane changes), the [`Bridge`] wiring, and a working
//! legacy→`msg` pump. What is stubbed: [`LegacyIngress`]/[`LegacyEgress`] (SOAP / file-drop),
//! [`Resolve`] (the signed directory), and [`IdentityMap`] (EDI mailbox ↔ HPI).

use msg_client::{Envelope, Hpi, MsgType, Recipient, Station};

/// A message as it exists on the HealthLink side. Identity is an EDI account + mailbox (reference
/// only); the HL7 message type shares `msg`'s [`MsgType`] shape, so it carries straight across.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyMessage {
    /// Sending EDI account + mailbox (HealthLink identity).
    pub from_mailbox: String,
    /// Destination EDI account + mailbox.
    pub to_mailbox: String,
    /// HL7 message type 4-tuple {application, standard, version, event}.
    pub msg_type: MsgType,
    pub body: Vec<u8>,
}

/// What can go wrong bridging.
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("legacy adapter not implemented: {0}")]
    NotImplemented(&'static str),
    #[error("no msg route for mailbox {0} (recipient not yet migrated / not in directory)")]
    Unroutable(String),
    #[error("msg client: {0}")]
    Client(String),
}

/// Pull messages queued on the HealthLink side — a SOAP HMS-Online poll, or a `C:\HLINK`
/// file-drop scan. Returns the batch ready to bridge into `msg`.
pub trait LegacyIngress {
    fn poll(&mut self) -> Result<Vec<LegacyMessage>, BridgeError>;
}

/// Write a message out to the HealthLink side, for a recipient still on the legacy broker.
pub trait LegacyEgress {
    fn deliver(&mut self, message: &LegacyMessage) -> Result<(), BridgeError>;
}

/// Resolve a destination facility to a `msg` recipient card. In production this is the signed
/// directory (`msg-directory`); the bridge forwards only to peers already migrated to `msg`.
pub trait Resolve {
    fn resolve(&self, hpi: &Hpi) -> Option<Recipient>;
}

/// Map a HealthLink mailbox / EDI account to an HPI facility — the binding migration depends on,
/// sourced from the sector directory.
pub trait IdentityMap {
    fn mailbox_to_hpi(&self, mailbox: &str) -> Option<Hpi>;
}

/// Translate a legacy message's routing into `msg` terms. The HL7 4-tuple is the `MsgType`
/// verbatim; only identity/addressing changes plane (handled by [`IdentityMap`] + [`Resolve`]).
#[must_use]
pub fn legacy_to_msg(message: &LegacyMessage) -> (MsgType, &[u8]) {
    (message.msg_type.clone(), &message.body)
}

/// Rebuild a legacy message from a delivered `msg` envelope + payload, for a recipient still on
/// HealthLink. The caller supplies the mailboxes from its [`IdentityMap`].
#[must_use]
pub fn msg_to_legacy(
    envelope: &Envelope,
    body: &[u8],
    from_mailbox: String,
    to_mailbox: String,
) -> LegacyMessage {
    LegacyMessage {
        from_mailbox,
        to_mailbox,
        msg_type: envelope.msg_type.clone(),
        body: body.to_vec(),
    }
}

/// The gateway: a `msg` [`Station`] plus the legacy-side adapters and the maps that connect them.
pub struct Bridge<I, E, R, M> {
    station: Station,
    ingress: I,
    #[allow(dead_code)] // egress is the msg->HealthLink direction, driven once adapters land.
    egress: E,
    resolve: R,
    identities: M,
}

impl<I: LegacyIngress, E: LegacyEgress, R: Resolve, M: IdentityMap> Bridge<I, E, R, M> {
    pub fn new(station: Station, ingress: I, egress: E, resolve: R, identities: M) -> Self {
        Self {
            station,
            ingress,
            egress,
            resolve,
            identities,
        }
    }

    /// One **HealthLink → `msg`** cycle: pull queued legacy messages, translate each, resolve its
    /// destination facility, and push it to that `msg` peer. Returns how many were forwarded; a
    /// message whose mailbox maps to no facility is skipped, one whose facility is not reachable
    /// on `msg` is [`BridgeError::Unroutable`] (it should stay on the legacy broker for now).
    ///
    /// The mirror (`msg → HealthLink`) drains the Station inbox and calls [`LegacyEgress`]; it is
    /// left as a TODO until a real egress adapter exists.
    pub async fn pump_inbound(&mut self) -> Result<usize, BridgeError> {
        let batch = self.ingress.poll()?;
        let mut forwarded = 0;
        for message in batch {
            let Some(hpi) = self.identities.mailbox_to_hpi(&message.to_mailbox) else {
                continue;
            };
            let Some(recipient) = self.resolve.resolve(&hpi) else {
                return Err(BridgeError::Unroutable(message.to_mailbox));
            };
            let (msg_type, body) = legacy_to_msg(&message);
            self.station
                .send_to(&recipient, msg_type, body)
                .await
                .map_err(|e| BridgeError::Client(e.to_string()))?;
            forwarded += 1;
        }
        Ok(forwarded)
    }

    #[must_use]
    pub fn station(&self) -> &Station {
        &self.station
    }
}

/// A no-op legacy side — the default until a real SOAP / file-drop adapter is wired. Ingress is
/// always empty; egress refuses rather than silently drop, so nothing is lost by accident.
pub struct NullLegacy;

impl LegacyIngress for NullLegacy {
    fn poll(&mut self) -> Result<Vec<LegacyMessage>, BridgeError> {
        Ok(Vec::new())
    }
}

impl LegacyEgress for NullLegacy {
    fn deliver(&mut self, _message: &LegacyMessage) -> Result<(), BridgeError> {
        Err(BridgeError::NotImplemented(
            "legacy egress (SOAP HMS-Online / C:\\HLINK file-drop)",
        ))
    }
}

/// An empty directory — resolves nothing (no peer has migrated yet).
pub struct NoDirectory;

impl Resolve for NoDirectory {
    fn resolve(&self, _hpi: &Hpi) -> Option<Recipient> {
        None
    }
}

/// An empty identity map — knows no mailbox→facility bindings.
pub struct NoIdentities;

impl IdentityMap for NoIdentities {
    fn mailbox_to_hpi(&self, _mailbox: &str) -> Option<Hpi> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type R = Result<(), Box<dyn std::error::Error>>;

    fn hl7() -> MsgType {
        MsgType {
            application: "SPECAUTH".into(),
            standard: "HL7".into(),
            version: "2.3.1".into(),
            event: "SAR^Z01".into(),
        }
    }

    #[test]
    fn hl7_type_carries_across_unchanged() {
        let legacy = LegacyMessage {
            from_mailbox: "MBX-A".into(),
            to_mailbox: "MBX-B".into(),
            msg_type: hl7(),
            body: b"MSH|...".to_vec(),
        };
        let (msg_type, body) = legacy_to_msg(&legacy);
        assert_eq!(msg_type, hl7(), "the HL7 4-tuple is the MsgType verbatim");
        assert_eq!(body, b"MSH|...");
    }

    struct OneShot(Vec<LegacyMessage>);
    impl LegacyIngress for OneShot {
        fn poll(&mut self) -> Result<Vec<LegacyMessage>, BridgeError> {
            Ok(std::mem::take(&mut self.0))
        }
    }
    struct MapTo(Hpi);
    impl IdentityMap for MapTo {
        fn mailbox_to_hpi(&self, _mailbox: &str) -> Option<Hpi> {
            Some(self.0.clone())
        }
    }
    struct ResolveTo(Recipient);
    impl Resolve for ResolveTo {
        fn resolve(&self, _hpi: &Hpi) -> Option<Recipient> {
            Some(self.0.clone())
        }
    }

    /// End to end: a message sitting on the legacy side is pulled, translated, and delivered to a
    /// real `msg` recipient — the cutover path in miniature.
    #[tokio::test]
    async fn bridges_a_legacy_message_into_msg() -> R {
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::sync::Mutex;

        let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|bridged referral";

        // A real msg recipient running a receive loop.
        let recipient = Arc::new(Mutex::new(Station::new(true).await?));
        // Build the card under a single lock — holding one guard and re-locking would deadlock.
        let card = {
            let r = recipient.lock().await;
            Recipient {
                hpi: Hpi("FAC-RECV".into()),
                org_pubkey: r.org_pubkey(),
                bundle: r.bundle().clone(),
                delegation: r.delegation(),
                peer: r.peer(),
            }
        };
        let rx = recipient.clone();
        let loop_handle = tokio::spawn(async move {
            for _ in 0..50 {
                let _ = rx.lock().await.process_grants();
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });

        // The bridge: its own msg station, one queued legacy message, a map + resolver to the peer.
        let legacy = LegacyMessage {
            from_mailbox: "MBX-SEND".into(),
            to_mailbox: "MBX-RECV".into(),
            msg_type: hl7(),
            body: payload.to_vec(),
        };
        let mut bridge = Bridge::new(
            Station::new(true).await?,
            OneShot(vec![legacy]),
            NullLegacy,
            ResolveTo(card),
            MapTo(Hpi("FAC-RECV".into())),
        );

        assert_eq!(
            bridge.pump_inbound().await?,
            1,
            "the legacy message was bridged into msg"
        );
        loop_handle.abort();

        let opened = recipient.lock().await.open_inbox();
        assert_eq!(opened.len(), 1);
        assert_eq!(
            opened[0].1, payload,
            "the recipient opens the bridged payload byte-identical"
        );
        Ok(())
    }
}

//! Two PMS instances (`Station`s) exchange a message over real sockets — the HealthLink
//! replacement in miniature.

use std::sync::Arc;
use std::time::Duration;

use msg_client::{
    BindingRecord, ClientError, Hpi, Recipient, RotationOutcome, SigningKey, Station, delegate,
};
use msg_core::{AckCode, DeliveryPath, DeliveryStatus, MsgType};
use tokio::sync::Mutex;

type R = Result<(), Box<dyn std::error::Error>>;

/// A recipient card from a live station, signed by the station's own org key.
fn card(hpi: &str, station: &Station) -> Recipient {
    Recipient {
        hpi: Hpi(hpi.into()),
        org_pubkey: station.org_pubkey(),
        bundle: station.bundle().clone(),
        delegation: station.delegation(),
        peer: station.peer(),
    }
}

/// A recipient card for `station`'s seal bundle + address, but delegated by an arbitrary org key
/// (so a test can drive org identity independently of the station).
fn card_with_org(hpi: &str, org: &SigningKey, station: &Station) -> Recipient {
    let subject = station.identity();
    Recipient {
        hpi: Hpi(hpi.into()),
        org_pubkey: org.verifying_key().to_bytes(),
        bundle: station.bundle().clone(),
        delegation: delegate(org, &subject),
        peer: station.peer(),
    }
}

fn hl7_msg_type() -> MsgType {
    MsgType {
        application: "SPECAUTH".into(),
        standard: "HL7".into(),
        version: "2.3.1".into(),
        event: "SAR^Z01".into(),
    }
}

/// Deterministic two-phase path: grant, recipient processes, deliver, open, ack.
#[tokio::test]
async fn station_to_station_explicit_handshake() -> R {
    let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|referral body";

    let mut recipient = Station::new(true).await?;
    let recipient_bundle = recipient.bundle().clone();
    let recipient_peer = recipient.peer();

    let mut sender = Station::new(true).await?;
    let sender_peer = sender.peer();

    let prepared = sender.prepare(&recipient_bundle, hl7_msg_type(), payload)?;
    let message_id = prepared.envelope.message_id;

    sender.send_grant(&prepared, &recipient_peer).await?;
    assert_eq!(recipient.process_grants()?, 1);
    assert!(
        sender
            .deliver_once(&prepared, &recipient_peer)
            .await?
            .is_some()
    );

    let opened = recipient.open_inbox();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].1, payload, "decrypted payload is byte-identical");

    // The recipient signs a receipt; the sender accepts it only because it verifies under the
    // recipient's org key — the non-repudiable delivery proof.
    recipient
        .ack(&sender_peer, message_id, AckCode::Accepted)
        .await?;
    assert_eq!(
        sender.verified_receipt(message_id, recipient.org_pubkey()),
        Some(AckCode::Accepted),
        "the signed receipt verifies under the recipient's pinned org key"
    );
    // A receipt checked against the wrong org key is not trusted.
    assert_eq!(sender.verified_receipt(message_id, [0; 32]), None);
    Ok(())
}

/// Store-and-forward: the recipient is offline when the sender sends, so the message is left
/// with a carrier and collected later. HealthLink's "recipient need not be online".
#[tokio::test]
async fn store_and_forward_via_carrier() -> R {
    let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|offline referral";

    // A carrier with ingest open — it holds ciphertext it cannot read.
    let carrier = Station::new(true).await?;
    carrier.set_carrier(true);
    let carrier_peer = carrier.peer();

    // The recipient: we use its published bundle + node id; it does not take part in the send.
    let mut recipient = Station::new(true).await?;
    let recipient_bundle = recipient.bundle().clone();
    let recipient_node = recipient.node_id();

    // Sender deposits with the carrier.
    let mut sender = Station::new(true).await?;
    let (id, status) = sender
        .send_via_carrier(
            &recipient_bundle,
            recipient_node,
            &carrier_peer,
            hl7_msg_type(),
            payload,
        )
        .await?;
    assert_eq!(status, DeliveryStatus::Delivered(DeliveryPath::Carrier));

    // Later: the recipient comes online and collects from the carrier.
    assert_eq!(recipient.collect(&carrier_peer).await?, 1);
    let opened = recipient.open_inbox();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0.message_id, id);
    assert_eq!(opened[0].1, payload, "collected payload is byte-identical");

    // The carrier cleared the mail on collection.
    assert_eq!(recipient.collect(&carrier_peer).await?, 0);
    Ok(())
}

/// Directory-routed send: the sender addresses the recipient by a signed card. The first send
/// pins that facility's org key (pin-on-first-use) and delivers; a card not delegated by its org
/// is refused; a different org claiming the same HPI is an identity conflict — the key-swap defence.
#[tokio::test]
async fn directory_routed_send_delivers_then_rejects_swap_and_bad_delegation() -> R {
    let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|referral addressed by HPI";

    let recipient = Arc::new(Mutex::new(Station::new(true).await?));
    let r_card = card("FAC-ONEONE", &*recipient.lock().await);

    let rx = recipient.clone();
    let loop_handle = tokio::spawn(async move {
        for _ in 0..50 {
            let _ = rx.lock().await.process_grants();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });

    let mut sender = Station::new(true).await?;
    // First send: pins the facility's org key (genesis) and delivers directly.
    let (_, status) = sender.send_to(&r_card, hl7_msg_type(), payload).await?;
    assert_eq!(status, DeliveryStatus::Delivered(DeliveryPath::Direct));
    loop_handle.abort();

    // Same facility, same org key: no change, still accepted.
    assert_eq!(sender.check_recipient(&r_card)?, RotationOutcome::Unchanged);

    // A card whose delegation does not match its bundle/org is refused before anything is sealed.
    let mut tampered = r_card.clone();
    if let Some(byte) = tampered.delegation.first_mut() {
        *byte ^= 0xff;
    }
    assert!(matches!(
        sender.check_recipient(&tampered),
        Err(ClientError::BadDelegation { .. })
    ));

    // A different org (its own valid delegation) claims the same HPI: pin-on-first-use refuses it.
    let impostor = Station::new(true).await?;
    let imp_card = card("FAC-ONEONE", &impostor);
    assert!(matches!(
        sender.check_recipient(&imp_card),
        Err(ClientError::IdentityConflict { .. })
    ));
    Ok(())
}

/// The seal bundle may rotate (e.g. new prekeys, or a fresh receiving identity) without a pin
/// conflict, as long as the new bundle is delegated by the same pinned org key. This is what the
/// org-key indirection buys over pinning the seal bundle directly.
#[tokio::test]
async fn seal_bundle_may_rotate_under_a_stable_org_key() -> R {
    let org = SigningKey::from_bytes(&[7u8; 32]);
    let mut sender = Station::new(true).await?;

    // Two different seal bundles (two stations), both delegated by the SAME org key.
    let b1 = Station::new(true).await?;
    let b2 = Station::new(true).await?;
    let card1 = card_with_org("FAC-ROT", &org, &b1);
    let card2 = card_with_org("FAC-ROT", &org, &b2);
    assert_ne!(
        b1.identity(),
        b2.identity(),
        "the two seal bundles really differ"
    );

    // First card pins the org key; the second (different seal bundle, same org) is Unchanged.
    assert_eq!(sender.check_recipient(&card1)?, RotationOutcome::Genesis);
    assert_eq!(sender.check_recipient(&card2)?, RotationOutcome::Unchanged);
    Ok(())
}

/// A legitimate org-key rotation (new key co-signed by the old) advances the pin via a signed
/// binding record, so a card delegated by the new org key then verifies cleanly — no conflict.
#[tokio::test]
async fn org_key_rotation_via_signed_record_advances_the_pin() -> R {
    let org_v1 = SigningKey::from_bytes(&[11u8; 32]);
    let org_v2 = SigningKey::from_bytes(&[22u8; 32]);
    let hpi = "FAC-ORGROT";

    let mut sender = Station::new(true).await?;
    let station = Station::new(true).await?;

    // Pinned to org v1.
    assert_eq!(
        sender.check_recipient(&card_with_org(hpi, &org_v1, &station))?,
        RotationOutcome::Genesis
    );

    // Before rotation, a card under org v2 is a conflict.
    assert!(matches!(
        sender.check_recipient(&card_with_org(hpi, &org_v2, &station)),
        Err(ClientError::IdentityConflict { .. })
    ));

    // Apply the signed rotation (v2 co-signed by v1) — the pin advances to v2.
    let rotation = BindingRecord::rotation(&org_v2, &org_v1, Hpi(hpi.into()), 2);
    assert_eq!(sender.apply_binding(rotation)?, RotationOutcome::Rotated);

    // Now a card under org v2 verifies as Unchanged.
    assert_eq!(
        sender.check_recipient(&card_with_org(hpi, &org_v2, &station))?,
        RotationOutcome::Unchanged
    );
    Ok(())
}

/// A station opened under a directory is the *same peer* after a restart: node id, published
/// identity, and pin-on-first-use decisions all survive being closed and reopened.
#[tokio::test]
async fn station_identity_survives_restart() -> R {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("msg-station-test-{nanos}"));
    let hpi = Hpi("FAC-RESTART".into());

    // A peer whose org identity we pin, so there is pin state to persist.
    let other = Station::new(true).await?;
    let other_card = card("FAC-RESTART", &other);

    let (node_id, identity, org_pubkey, pinned) = {
        let mut station = Station::open(&dir, true).await?;
        assert_eq!(
            station.check_recipient(&other_card)?,
            RotationOutcome::Genesis
        );
        (
            station.node_id(),
            station.identity(),
            station.org_pubkey(),
            station.pinned(&hpi),
        )
    };
    assert!(pinned.is_some(), "the facility was pinned before restart");

    // Reopen from the same directory — a fresh process would see exactly this.
    let reopened = Station::open(&dir, true).await?;
    assert_eq!(reopened.node_id(), node_id, "same iroh node id (same peer)");
    assert_eq!(reopened.identity(), identity, "same published seal bundle");
    assert_eq!(
        reopened.org_pubkey(),
        org_pubkey,
        "same org identity across restart"
    );
    assert_eq!(
        reopened.pinned(&hpi),
        pinned,
        "pin-on-first-use survives the restart"
    );

    // The restored pin still catches a swapped org key for that facility.
    let mut reopened = reopened;
    let impostor = Station::new(true).await?;
    assert!(matches!(
        reopened.check_recipient(&card("FAC-RESTART", &impostor)),
        Err(ClientError::IdentityConflict { .. })
    ));

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Received mail survives a restart: a station opened under a directory receives a message, is
/// closed, and reopened — and `open_inbox` still returns that message, decrypted byte-identical,
/// with no help from the sender. This is the durable-inbox counterpart to the carrier mailbox.
#[tokio::test]
async fn station_inbox_survives_restart() -> R {
    let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|durable referral body";
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("msg-inbox-test-{nanos}"));

    let message_id = {
        // Recipient persists under `dir`; sender is ephemeral and takes part only in this send.
        let mut recipient = Station::open(&dir, true).await?;
        let recipient_bundle = recipient.bundle().clone();
        let recipient_peer = recipient.peer();

        let mut sender = Station::new(true).await?;
        let prepared = sender.prepare(&recipient_bundle, hl7_msg_type(), payload)?;
        let message_id = prepared.envelope.message_id;

        sender.send_grant(&prepared, &recipient_peer).await?;
        assert_eq!(recipient.process_grants()?, 1);
        assert!(
            sender
                .deliver_once(&prepared, &recipient_peer)
                .await?
                .is_some()
        );

        let opened = recipient.open_inbox();
        assert_eq!(opened.len(), 1, "received before restart");
        assert_eq!(opened[0].1, payload);
        message_id
        // recipient dropped here — a fresh process would start from disk.
    };

    // Reopen from the same directory: the mail is reloaded from inbox.cbor and still opens under
    // the joined group persisted in station.cbor — no re-send, no carrier.
    let reopened = Station::open(&dir, true).await?;
    let opened = reopened.open_inbox();
    assert_eq!(opened.len(), 1, "received mail survived the restart");
    assert_eq!(opened[0].0.message_id, message_id);
    assert_eq!(
        opened[0].1, payload,
        "decrypted payload is byte-identical after restart"
    );

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// The real app path: `send()` with a recipient running a receive loop concurrently.
#[tokio::test]
async fn station_send_with_receive_loop() -> R {
    let payload = b"MSH|^~\\&|EVO|CLINIC-A|...|lab result body";

    let recipient = Arc::new(Mutex::new(Station::new(true).await?));
    let recipient_bundle = recipient.lock().await.bundle().clone();
    let recipient_peer = recipient.lock().await.peer();

    // Receive loop: process grants as they arrive (what a running instance does).
    let rx = recipient.clone();
    let loop_handle = tokio::spawn(async move {
        for _ in 0..50 {
            let _ = rx.lock().await.process_grants();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });

    let mut sender = Station::new(true).await?;
    let (_, status) = sender
        .send(&recipient_bundle, &recipient_peer, hl7_msg_type(), payload)
        .await?;
    assert_eq!(status, DeliveryStatus::Delivered(DeliveryPath::Direct));

    loop_handle.abort();

    // Delivery succeeded, so the recipient must have processed the grant (joined + registered
    // its tag) — the mail opens.
    let guard = recipient.lock().await;
    let opened = guard.open_inbox();
    assert_eq!(opened.len(), 1, "one message delivered and opened");
    assert_eq!(opened[0].1, payload, "decrypted payload is byte-identical");
    Ok(())
}

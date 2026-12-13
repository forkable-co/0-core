//! End-to-end: deliver a sealed message to a peer over a real socket, collect it back, ack it.
//! Mirrors evo-seeder's `tests/transport.rs`, proving Plane 1 (direct push) stands up.

use msg_core::store::MemoryStore;
use msg_core::{
    AckCode, Envelope, Id, MsgType, PublicKey, ReaderTag, Segment, SegmentId, SignedReceipt,
};
use msg_net::{Node, bind_client, deliver};

type R = Result<(), Box<dyn std::error::Error>>;

fn sample_message() -> (Envelope, Segment) {
    let segment = Segment {
        secret_id: [3; 32],
        nonce: [4; 24],
        ciphertext: vec![10, 20, 30, 40],
    };
    let envelope = Envelope {
        message_id: Id(SegmentId::of(&segment).0),
        sender: PublicKey([1; 32]),
        recipients: vec![ReaderTag([2; 32])],
        msg_type: MsgType {
            application: "SPECAUTH".into(),
            standard: "HL7".into(),
            version: "2.3.1".into(),
            event: "SAR^Z01".into(),
        },
        created_at: 1_700_000_000_000,
        reply_to: None,
    };
    (envelope, segment)
}

#[tokio::test]
async fn deliver_collect_ack_over_socket() -> R {
    // A recipient/carrier node with ingest open, on a throwaway local-only network.
    let net = msg_net::network_id("test-deliver");
    let server =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    server.set_ingest(true);
    let alpn = server.alpn().to_vec();

    // A separate sender endpoint (one peer, one endpoint).
    let client = bind_client(true).await?;
    let (envelope, segment) = sample_message();
    let expected = SegmentId::of(&segment);

    // Deliver directly.
    let accepted = deliver(&client, server.addr(), &alpn, &envelope, &segment).await?;
    assert_eq!(
        accepted,
        Some(expected),
        "delivery should be accepted with the segment's id"
    );
    assert_eq!(server.held(), 1, "server should now hold the segment");
    assert_eq!(
        server.inbox(),
        vec![envelope.clone()],
        "envelope should land in the inbox"
    );

    // The peer holds it, and serves it back intact.
    assert!(msg_net::has(&client, server.addr(), &alpn, expected).await?);
    let collected = msg_net::collect(&client, server.addr(), &alpn, expected).await?;
    assert!(
        collected.as_ref() == Some(&segment),
        "collected segment should be byte-identical"
    );

    // An unknown id is honestly absent.
    assert!(
        msg_net::collect(&client, server.addr(), &alpn, SegmentId([0; 32]))
            .await?
            .is_none()
    );

    // Ack the message; the server records it.
    // The transport carries a signed receipt verbatim (it does not verify — that is the sender's
    // job in msg-client); here we just check it round-trips and is stored.
    let receipt = SignedReceipt {
        message_id: envelope.message_id,
        code: AckCode::Accepted,
        signer: [7; 32],
        sig: vec![9; 64],
    };
    msg_net::ack(&client, server.addr(), &alpn, receipt.clone()).await?;
    assert_eq!(server.acks(), vec![receipt]);

    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn recipient_accepts_mail_addressed_to_its_tag_without_carrier_ingest() -> R {
    let net = msg_net::network_id("test-recipient");
    // A recipient (not a carrier): ingest stays closed, but it registers its reader tag.
    let server =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    let my_tag = ReaderTag([2; 32]); // the sample message is addressed to this tag
    server.accept_for(my_tag);
    let alpn = server.alpn().to_vec();

    let client = bind_client(true).await?;
    let (envelope, segment) = sample_message();
    let accepted = deliver(&client, server.addr(), &alpn, &envelope, &segment).await?;
    assert_eq!(
        accepted,
        Some(SegmentId::of(&segment)),
        "mail addressed to us is accepted"
    );

    // Mail addressed to someone else is refused (ingest is closed, tag not ours).
    let (mut other, other_seg) = sample_message();
    other.recipients = vec![ReaderTag([99; 32])];
    assert_eq!(
        deliver(&client, server.addr(), &alpn, &other, &other_seg).await?,
        None,
        "mail for a tag we don't hold is refused when carrier ingest is closed"
    );

    server.shutdown().await?;
    Ok(())
}

/// A carrier with a persistent mailbox holds deposited mail across a restart, and a collection
/// clears it durably. Plane 2's "the recipient need not be online" must also survive the carrier
/// bouncing.
#[tokio::test]
async fn carrier_mailbox_survives_restart() -> R {
    let net = msg_net::network_id("test-durable-mailbox");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("msg-carrier-mailbox-{nanos}"));
    std::fs::create_dir_all(&dir)?;
    let mailbox_path = dir.join("mailbox.cbor");
    let key_bytes = iroh::SecretKey::generate().to_bytes();
    // The recipient is a real node: collection is authenticated to its iroh identity, so it must
    // collect from its own endpoint (a stranger cannot drain its mail — see the next test).
    let recipient_node =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    let recipient = recipient_node.node_id();
    let (envelope, segment) = sample_message();

    // Carrier #1: ingest open, persistent mailbox. Deposit a bundle, then shut down.
    {
        let carrier = Node::spawn_on_with_mailbox(
            MemoryStore::new(),
            iroh::SecretKey::from_bytes(&key_bytes),
            &net,
            true,
            Some(mailbox_path.clone()),
        )
        .await?;
        carrier.set_ingest(true);
        let client = bind_client(true).await?;
        let ok = msg_net::deposit(
            &client,
            carrier.addr(),
            carrier.alpn(),
            recipient,
            vec![1, 2, 3],
            &envelope,
            &segment,
        )
        .await?;
        assert!(ok, "deposit accepted by the carrier");
        assert_eq!(carrier.mail_held(), 1);
        carrier.shutdown().await?;
    }

    // Carrier #2: same mailbox file (a restart). It still holds the deposited bundle.
    let carrier = Node::spawn_on_with_mailbox(
        MemoryStore::new(),
        iroh::SecretKey::from_bytes(&key_bytes),
        &net,
        true,
        Some(mailbox_path.clone()),
    )
    .await?;
    carrier.set_ingest(true);
    assert_eq!(
        carrier.mail_held(),
        1,
        "held mail survived the carrier restart"
    );

    // The recipient collects from its own (authenticated) endpoint.
    let mail = msg_net::collect_mail(
        recipient_node.endpoint(),
        carrier.addr(),
        carrier.alpn(),
        recipient,
    )
    .await?;
    assert_eq!(mail.len(), 1);
    assert!(
        mail[0].envelope == envelope && mail[0].segment == segment,
        "collected bundle is byte-identical"
    );
    assert_eq!(carrier.mail_held(), 0, "collection drained the mailbox");
    carrier.shutdown().await?;
    recipient_node.shutdown().await?;

    // A third open sees the cleared state — the collection was persisted, not just in-memory.
    let reopened = Node::spawn_on_with_mailbox(
        MemoryStore::new(),
        iroh::SecretKey::from_bytes(&key_bytes),
        &net,
        true,
        Some(mailbox_path),
    )
    .await?;
    assert_eq!(
        reopened.mail_held(),
        0,
        "the drain was persisted across the restart"
    );
    reopened.shutdown().await?;

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Collection auth: a carrier serves store-and-forward mail only to the recipient it is filed
/// under (the identity the QUIC handshake proves), never to a stranger who merely names the id.
#[tokio::test]
async fn collect_is_refused_for_a_non_recipient() -> R {
    let net = msg_net::network_id("test-collect-auth");
    let carrier =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    carrier.set_ingest(true);

    // Recipient R, with a bundle deposited for it by some sender.
    let recipient =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    let (envelope, segment) = sample_message();
    let sender = bind_client(true).await?;
    assert!(
        msg_net::deposit(
            &sender,
            carrier.addr(),
            carrier.alpn(),
            recipient.node_id(),
            vec![1, 2, 3],
            &envelope,
            &segment,
        )
        .await?,
        "deposit for R accepted"
    );

    // An eavesdropper names R's id but connects as itself: it gets nothing, and R's mail is intact.
    let attacker =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    let stolen = msg_net::collect_mail(
        attacker.endpoint(),
        carrier.addr(),
        carrier.alpn(),
        recipient.node_id(),
    )
    .await?;
    assert!(stolen.is_empty(), "a non-recipient cannot drain R's mail");
    assert_eq!(carrier.mail_held(), 1, "R's mail was not touched");

    // R itself collects from its authenticated endpoint and gets it.
    let mine = msg_net::collect_mail(
        recipient.endpoint(),
        carrier.addr(),
        carrier.alpn(),
        recipient.node_id(),
    )
    .await?;
    assert_eq!(mine.len(), 1, "the real recipient collects its mail");

    attacker.shutdown().await?;
    recipient.shutdown().await?;
    carrier.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn delivery_is_refused_when_ingest_is_closed() -> R {
    let net = msg_net::network_id("test-refuse");
    // ingest left closed (the default) — a write is a DoS surface.
    let server =
        Node::spawn_on(MemoryStore::new(), iroh::SecretKey::generate(), &net, true).await?;
    let alpn = server.alpn().to_vec();

    let client = bind_client(true).await?;
    let (envelope, segment) = sample_message();

    let accepted = deliver(&client, server.addr(), &alpn, &envelope, &segment).await?;
    assert_eq!(
        accepted, None,
        "a node with ingest closed must refuse delivery"
    );
    assert_eq!(server.held(), 0);

    server.shutdown().await?;
    Ok(())
}

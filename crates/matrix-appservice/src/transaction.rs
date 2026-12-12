//! Inbound transactions — the events the homeserver pushes to this appservice.
//!
//! The homeserver batches events we're interested in and PUTs them to our `url`. Each batch is a
//! *transaction* with a monotonically-increasing id; we must be idempotent (the homeserver retries a
//! transaction until we 200 it, so the same id can arrive twice — see [`crate::dedup`]). This module
//! models the pushed batch. What an app *does* with each event is injected via
//! [`crate::http::EventSink`]; `content` stays opaque JSON so app-specific and E2EE payloads pass
//! through untouched.

use serde::{Deserialize, Serialize};

/// A single event as the homeserver pushes it. Only the fields common to all events are modelled;
/// `content` stays opaque JSON so unknown/E2EE/app-specific payloads pass through untouched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Opaque event id, e.g. `$abc...`. Used for idempotency and provenance.
    pub event_id: String,
    /// The room this event belongs to.
    pub room_id: String,
    /// Sender's user id.
    pub sender: String,
    /// Event type, e.g. `m.room.message` or a custom app event type.
    #[serde(rename = "type")]
    pub kind: String,
    /// `state_key` is present iff this is a state event — the homeserver distinguishes state from
    /// message events by its *presence*, not by the type string (so custom state types work).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_key: Option<String>,
    /// The event content, left as raw JSON.
    pub content: serde_json::Value,
}

impl Event {
    /// True if this is a state event (has a `state_key`), per the Matrix appservice spec.
    #[must_use]
    pub fn is_state(&self) -> bool {
        self.state_key.is_some()
    }
}

/// A pushed transaction: the batch of events plus its id (for idempotency).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    /// Opaque, monotonically increasing per homeserver. Dedupe on this.
    pub txn_id: String,
    pub events: Vec<Event>,
}

/// The JSON body of a `PUT …/transactions/{txnId}` push. The `txn_id` travels in the URL path, so the
/// body carries only the events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionBody {
    pub events: Vec<Event>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(kind: &str, content: serde_json::Value) -> Event {
        Event {
            event_id: "$e1".to_owned(),
            room_id: "!room:example.org".to_owned(),
            sender: "@drwho:example.org".to_owned(),
            kind: kind.to_owned(),
            state_key: None,
            content,
        }
    }

    #[test]
    fn message_is_not_state() {
        let ev = msg(
            "m.room.message",
            json!({ "body": "hi", "msgtype": "m.text" }),
        );
        assert!(!ev.is_state());
    }

    #[test]
    fn state_events_are_flagged_by_state_key_presence() {
        let mut ev = msg("m.room.member", json!({ "membership": "join" }));
        ev.state_key = Some("@drwho:example.org".to_owned());
        assert!(ev.is_state());
    }

    #[test]
    fn transaction_round_trips() {
        let txn = Transaction {
            txn_id: "1".to_owned(),
            events: vec![msg(
                "m.room.message",
                json!({ "body": "hi", "msgtype": "m.text" }),
            )],
        };
        let json = serde_json::to_string(&txn).unwrap();
        let back: Transaction = serde_json::from_str(&json).unwrap();
        assert_eq!(txn, back);
    }
}

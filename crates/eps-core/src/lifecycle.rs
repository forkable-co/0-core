//! The EPS script/item **lifecycle state machine** (per the NZePS status model, `EpsStatusEnum`).
//! A reduced, typed subset of the legacy's 25
//! status codes — the states we actually drive — with the legacy wire **Code** kept for broker
//! conformance ([`ScriptStatus::wire_code`]). Illegal transitions are refused, not represented: there
//! is no "dispensed before sent" or "resurrect a cancelled script" path a caller can take.

use serde::{Deserialize, Serialize};

/// A refused lifecycle transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("illegal EPS transition {from:?} -> {to:?}")]
pub struct IllegalTransition {
    pub from: ScriptStatus,
    pub to: ScriptStatus,
}

/// Script-level status. Stored in the DB as the snake_case [`ScriptStatus::as_str`]; the legacy wire
/// Code (W/P/A/J/D/C) is [`ScriptStatus::wire_code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptStatus {
    /// Minted, outbox-pending — the reactor just created it (legacy `W` ToBeSent).
    ToBeSent,
    /// Handed to the transport, awaiting broker accept (legacy `P` Pending).
    Pending,
    /// Accepted by NZePS, live for dispensing (legacy `A` Active).
    Active,
    /// Send/accept failed — **the exception-worklist state** (legacy `J` SubmitFailed).
    SubmitFailed,
    /// Every item dispensed; terminal (legacy `D` DispensingComplete).
    DispensingComplete,
    /// Cancelled by a clinical act; terminal (legacy `C` Cancelled).
    Cancelled,
}

impl ScriptStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ScriptStatus::ToBeSent => "to_be_sent",
            ScriptStatus::Pending => "pending",
            ScriptStatus::Active => "active",
            ScriptStatus::SubmitFailed => "submit_failed",
            ScriptStatus::DispensingComplete => "dispensing_complete",
            ScriptStatus::Cancelled => "cancelled",
        }
    }

    pub fn from_db(s: &str) -> Option<ScriptStatus> {
        Some(match s {
            "to_be_sent" => ScriptStatus::ToBeSent,
            "pending" => ScriptStatus::Pending,
            "active" => ScriptStatus::Active,
            "submit_failed" => ScriptStatus::SubmitFailed,
            "dispensing_complete" => ScriptStatus::DispensingComplete,
            "cancelled" => ScriptStatus::Cancelled,
            _ => return None,
        })
    }

    /// The legacy `EPSSTATUS.Code` for the wire/broker (eps-nzeps-spec §2).
    pub fn wire_code(self) -> char {
        match self {
            ScriptStatus::ToBeSent => 'W',
            ScriptStatus::Pending => 'P',
            ScriptStatus::Active => 'A',
            ScriptStatus::SubmitFailed => 'J',
            ScriptStatus::DispensingComplete => 'D',
            ScriptStatus::Cancelled => 'C',
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            ScriptStatus::DispensingComplete | ScriptStatus::Cancelled
        )
    }

    /// Whether this status sits on the human exception worklist (vs flowing silently).
    pub fn needs_attention(self) -> bool {
        matches!(self, ScriptStatus::SubmitFailed)
    }

    /// The allowed next states — the modern, event/signal-driven lifecycle (not manual clicks).
    fn allows(self, to: ScriptStatus) -> bool {
        use ScriptStatus::*;
        matches!(
            (self, to),
            (ToBeSent, Pending)              // worker picks it up
                | (ToBeSent, Cancelled)      // cancelled before it ever left
                | (Pending, Active)          // broker accepted
                | (Pending, SubmitFailed)    // send/accept failed
                | (Pending, Cancelled)       // clinical cancel while mid-send
                | (SubmitFailed, Pending)    // retry
                | (SubmitFailed, Cancelled)  // give up / clinical cancel
                | (Active, DispensingComplete)
                | (Active, Cancelled)
        )
    }

    /// Transition, or refuse. A no-op (`self == to`) is refused so callers don't silently double-fire.
    pub fn transition(self, to: ScriptStatus) -> Result<ScriptStatus, IllegalTransition> {
        if self.allows(to) {
            Ok(to)
        } else {
            Err(IllegalTransition { from: self, to })
        }
    }
}

/// Item-level status, advanced by inbound dispense/cancel notifications (Phase D).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Valid,
    Dispensed,
    Cancelled,
}

impl ItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemStatus::Valid => "valid",
            ItemStatus::Dispensed => "dispensed",
            ItemStatus::Cancelled => "cancelled",
        }
    }

    pub fn from_db(s: &str) -> Option<ItemStatus> {
        Some(match s {
            "valid" => ItemStatus::Valid,
            "dispensed" => ItemStatus::Dispensed,
            "cancelled" => ItemStatus::Cancelled,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_mint_to_dispensed() {
        let s = ScriptStatus::ToBeSent;
        let s = s.transition(ScriptStatus::Pending).expect("send");
        let s = s.transition(ScriptStatus::Active).expect("accepted");
        let s = s
            .transition(ScriptStatus::DispensingComplete)
            .expect("dispensed");
        assert!(s.is_terminal());
    }

    #[test]
    fn retry_after_failure_then_cancel() {
        let s = ScriptStatus::Pending
            .transition(ScriptStatus::SubmitFailed)
            .expect("fail");
        assert!(s.needs_attention());
        let s = s.transition(ScriptStatus::Pending).expect("retry");
        assert_eq!(s, ScriptStatus::Pending);
    }

    #[test]
    fn cannot_dispense_before_active() {
        let err = ScriptStatus::ToBeSent
            .transition(ScriptStatus::DispensingComplete)
            .unwrap_err();
        assert_eq!(err.from, ScriptStatus::ToBeSent);
    }

    #[test]
    fn terminal_states_are_dead_ends() {
        assert!(
            ScriptStatus::Cancelled
                .transition(ScriptStatus::Active)
                .is_err()
        );
        assert!(
            ScriptStatus::DispensingComplete
                .transition(ScriptStatus::Pending)
                .is_err()
        );
    }

    #[test]
    fn no_op_transition_is_refused() {
        assert!(
            ScriptStatus::Pending
                .transition(ScriptStatus::Pending)
                .is_err()
        );
    }

    #[test]
    fn status_strings_round_trip_and_map_to_wire_codes() {
        for s in [
            ScriptStatus::ToBeSent,
            ScriptStatus::Pending,
            ScriptStatus::Active,
            ScriptStatus::SubmitFailed,
            ScriptStatus::DispensingComplete,
            ScriptStatus::Cancelled,
        ] {
            assert_eq!(ScriptStatus::from_db(s.as_str()), Some(s));
            assert!(s.wire_code().is_ascii_uppercase());
        }
    }
}

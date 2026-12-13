//! Triage domain — a request on the allocation list (an item the clinician works).

use crate::engine::UrgencyBand;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Where an allocation item sits. `queued` is the only non-worked state; the other four are the
/// clinician's dispositions. The tool never moves an item off `queued` itself (no auto-book / auto-defer
/// — see the capability docs); a human does, via [`Disposition`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllocationStatus {
    /// On the list, not yet worked.
    Queued,
    /// Managed over the phone / message — no in-person booking needed (the GP-triage happy path).
    ManagedRemotely,
    /// A booking was made.
    Booked,
    /// Sent to another service/clinician (e.g. Healthline, pharmacy, ED).
    Routed,
    /// Taken off the list without a terminal clinical action (e.g. patient withdrew, duplicate).
    Withdrawn,
}

impl AllocationStatus {
    /// Parse the stored `snake_case` status (see the `status` CHECK in migration 0063).
    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "managed_remotely" => Some(Self::ManagedRemotely),
            "booked" => Some(Self::Booked),
            "routed" => Some(Self::Routed),
            "withdrawn" => Some(Self::Withdrawn),
            _ => None,
        }
    }

    pub fn as_db(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::ManagedRemotely => "managed_remotely",
            Self::Booked => "booked",
            Self::Routed => "routed",
            Self::Withdrawn => "withdrawn",
        }
    }
}

/// A clinician's disposition of a queued item. Deliberately **excludes** `Queued`: by construction a
/// disposition can only move an item *off* the list, never re-queue it, and the API accepts exactly this
/// type so "set it back to queued" is unrepresentable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    ManagedRemotely,
    Booked,
    Routed,
    Withdrawn,
}

impl Disposition {
    /// The [`AllocationStatus`] this disposition sets.
    pub fn status(self) -> AllocationStatus {
        match self {
            Self::ManagedRemotely => AllocationStatus::ManagedRemotely,
            Self::Booked => AllocationStatus::Booked,
            Self::Routed => AllocationStatus::Routed,
            Self::Withdrawn => AllocationStatus::Withdrawn,
        }
    }

    pub fn as_db(self) -> &'static str {
        self.status().as_db()
    }
}

/// A request sitting on a practice's allocation list after prioritisation. The operational row is
/// **Plane B** (carries `tenant_id`, RLS-scoped); the clinical facts it was prioritised from are
/// Plane A (the shared longitudinal record) and are **not** copied here.
#[derive(Clone, Debug, Serialize)]
pub struct AllocationItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    /// The floor-respecting band the engine assigned.
    pub band: UrgencyBand,
    /// Within-band ranking score.
    pub priority_score: u32,
    pub status: AllocationStatus,
    pub flagged_for_outreach: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

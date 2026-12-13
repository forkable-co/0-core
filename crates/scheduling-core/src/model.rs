//! Scheduling domain — just provider availability now (bookings/queue moved to the `encounter` spine).

use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

/// A provider availability window (the roster the slot engine computes against).
#[derive(Clone, Debug, Serialize)]
pub struct Availability {
    pub id: Uuid,
    pub provider_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub end: OffsetDateTime,
    pub slot_minutes: i64,
}

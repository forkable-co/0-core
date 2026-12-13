//! Domain structs for a persisted EPS script + its items.

use time::OffsetDateTime;
use uuid::Uuid;

use crate::lifecycle::{ItemStatus, ScriptStatus};

/// A persisted e-script (header) with its items.
#[derive(Clone, Debug)]
pub struct EpsScript {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The "primary" prescription (the first item). Items each carry their own `prescription_id`.
    pub prescription_id: Uuid,
    /// The consult this script was batched from, if any (standalone renewals have none).
    pub encounter_id: Option<Uuid>,
    pub patient_id: Uuid,
    pub prescriber_id: Option<Uuid>,
    pub scid: String,
    pub original_scid: Option<String>,
    pub status: ScriptStatus,
    /// Patient-nominated pharmacy (the routing seam) — not a reception lookup at point of care.
    pub destination_agency: Option<String>,
    pub function_type: String,
    pub version_number: i32,
    pub retry_cnt: i32,
    pub status_reason: Option<String>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub items: Vec<EpsScriptItem>,
}

#[derive(Clone, Debug)]
pub struct EpsScriptItem {
    pub id: Uuid,
    /// The clinical prescription this item transmits (the per-item cancel/dispense anchor).
    pub prescription_id: Option<Uuid>,
    pub sequence: i32,
    pub drug_code: String,
    pub drug_system: String,
    pub drug_name: String,
    pub status: ItemStatus,
    pub dispense_notification: Option<String>,
    pub cancellation_reason: Option<String>,
}

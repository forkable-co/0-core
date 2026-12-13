//! Resource/roster domain types (the DB shape). Mapping to the pure [`crate::roster`] engine views
//! happens in the service.

use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Provider,
    Room,
    Equipment,
    Telehealth,
    /// A named clinic/session with no room or equipment requirement — e.g. "phone-triage" or
    /// "on-call-gp". Staff are assigned to it over time ([`ClinicAssignment`]); whoever is on it now
    /// inherits its name as an addressable duty role (secure-messaging plan, role addressing).
    Virtual,
}

impl ResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ResourceKind::Provider => "provider",
            ResourceKind::Room => "room",
            ResourceKind::Equipment => "equipment",
            ResourceKind::Telehealth => "telehealth",
            ResourceKind::Virtual => "virtual",
        }
    }
    pub fn from_db(s: &str) -> Option<ResourceKind> {
        Some(match s {
            "provider" => ResourceKind::Provider,
            "room" => ResourceKind::Room,
            "equipment" => ResourceKind::Equipment,
            "telehealth" => ResourceKind::Telehealth,
            "virtual" => ResourceKind::Virtual,
            _ => return None,
        })
    }
}

/// A time-bounded assignment of a staff member to a virtual clinic (duty role). A user may hold
/// several concurrent assignments across different clinics; there is no single-clinic constraint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClinicAssignment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The virtual clinic resource being staffed.
    pub resource_id: Uuid,
    /// The assigned staff member (iam user id).
    pub user_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

#[derive(Clone, Debug)]
pub struct Resource {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: ResourceKind,
    pub name: String,
    pub location: Option<String>,
    pub provider_ref: Option<Uuid>,
    /// A provider's default/home room (a room resource), pulled in when booking the provider.
    pub default_room_id: Option<Uuid>,
    pub active: bool,
    /// The sub-practice site (org node, kind `site`) this resource belongs to; `None` = practice-wide,
    /// visible at every site. The optional Plane-B site layer within the tenant.
    pub site_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub struct RosterRule {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub resource_id: Uuid,
    pub weekday: i16,
    pub start_min: i32,
    pub end_min: i32,
    pub slot_minutes: i32,
    pub session_type: Option<String>,
    pub valid_from: Date,
    pub valid_to: Option<Date>,
    pub cycle_len: i16,
    pub cycle_week: i16,
}

#[derive(Clone, Debug)]
pub struct RosterException {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub resource_id: Uuid,
    pub on_date: Date,
    pub kind: String,
    pub start_min: Option<i32>,
    pub end_min: Option<i32>,
    pub slot_minutes: Option<i32>,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Reservation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub resource_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub patient_id: Option<Uuid>,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub label: Option<String>,
}

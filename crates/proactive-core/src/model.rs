//! Proactive domain — a raised recall instance.

use serde::{Serialize, Serializer};
use time::Date;
use uuid::Uuid;

/// A recall the engine raised for a patient (something they're due for).
#[derive(Clone, Debug, Serialize)]
pub struct Recall {
    pub id: Uuid,
    pub patient_id: Uuid,
    pub rule_code: String,
    pub description: String,
    /// Serialized as `YYYY-MM-DD`.
    #[serde(serialize_with = "ser_date")]
    pub due_date: Date,
    /// `due` | `completed` | `dismissed`.
    pub status: String,
    pub reason: Option<String>,
}

fn ser_date<S: Serializer>(d: &Date, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&d.to_string())
}

use serde::{Deserialize, Serialize};

/// FHIR R4 `Patient` (the subset Phase 0 exposes). `resourceType` is fixed to `"Patient"`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Patient {
    #[serde(rename = "resourceType")]
    pub resource_type: ResourceType,

    /// Logical id of the resource (our surrogate UUID, as a string).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,

    /// Business identifiers — NHI, HPI/CPN, etc. (see [`crate::systems`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifier: Vec<Identifier>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub name: Vec<HumanName>,

    /// `male` | `female` | `other` | `unknown`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,

    /// Date of birth as `YYYY-MM-DD`.
    #[serde(rename = "birthDate", skip_serializing_if = "Option::is_none")]
    pub birth_date: Option<String>,

    /// Postal/physical address(es). IPS allows 0..*; we emit the residential address when known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub address: Vec<Address>,

    /// Whether the record is in active use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

/// Fixed-value discriminant so we always emit `"resourceType": "Patient"`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ResourceType {
    Patient,
}

impl Default for Patient {
    fn default() -> Self {
        Self {
            resource_type: ResourceType::Patient,
            id: None,
            identifier: Vec::new(),
            name: Vec::new(),
            gender: None,
            birth_date: None,
            address: Vec::new(),
            active: None,
        }
    }
}

/// FHIR R4 `Address` (the subset we populate from the structured patient address / eSAM).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Address {
    /// `home` | `work` | `temp` | ...
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub use_: Option<String>,
    /// `postal` | `physical` | `both`.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// Street address lines (house number + street, unit, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line: Vec<String>,
    /// City / town.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    /// District — suburb / territorial authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
    #[serde(rename = "postalCode", skip_serializing_if = "Option::is_none")]
    pub postal_code: Option<String>,
    /// ISO country (we emit `NZ`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identifier {
    /// The namespace URI (e.g. [`crate::systems::NHI`]).
    pub system: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HumanName {
    /// `official` | `usual` | ...
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub use_: Option<String>,
    /// Family name (surname).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// Given names, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<String>,
}

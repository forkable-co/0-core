use crate::patient::Patient;
use serde::{Deserialize, Serialize};

/// A FHIR R4 `Bundle` of type `searchset` — what a FHIR search (`GET /fhir/Patient?...`) returns.
/// Generic over the one resource type Phase 1 searches (Patient); later phases make this an enum of
/// resource types or use `serde_json::Value` entries.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bundle {
    #[serde(rename = "resourceType")]
    pub resource_type: BundleResourceType,
    #[serde(rename = "type")]
    pub bundle_type: String,
    /// Total number of matches (not just those on this page).
    pub total: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry: Vec<BundleEntry>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BundleResourceType {
    Bundle,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BundleEntry {
    pub resource: Patient,
}

impl Bundle {
    /// Build a `searchset` Bundle from matched patients.
    pub fn searchset(patients: Vec<Patient>) -> Self {
        let total = patients.len();
        Self {
            resource_type: BundleResourceType::Bundle,
            bundle_type: "searchset".to_string(),
            total,
            entry: patients
                .into_iter()
                .map(|resource| BundleEntry { resource })
                .collect(),
        }
    }
}

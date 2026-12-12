//! FHIR R4 `Immunization` — modelled for the AIR (Aotearoa Immunisation Register) accessible-data set.
//! Boundary wire-format only (see crate docs). AIR-specific extensions (diluent batch/expiry, the
//! contact person who attended) are not yet modelled — they need the AIR IG StructureDefinition
//! extension URLs and are a follow-up.

use crate::Identifier;
use crate::datatype::{Annotation, CodeableConcept, Quantity, Reference};
use serde::{Deserialize, Serialize};

/// FHIR R4 `Immunization`. `resourceType` is fixed to `"Immunization"`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Immunization {
    #[serde(rename = "resourceType")]
    pub resource_type: ResourceType,

    /// Logical id of the resource (the AIR immunisation event id, as a string) when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,

    /// Business identifiers for the event.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifier: Vec<Identifier>,

    /// `completed` | `entered-in-error` | `not-done` (required in FHIR).
    pub status: String,

    /// Why the immunisation was not done (present when `status` is `not-done`).
    #[serde(rename = "statusReason", skip_serializing_if = "Option::is_none")]
    pub status_reason: Option<CodeableConcept>,

    /// The vaccine product administered (required).
    #[serde(rename = "vaccineCode")]
    pub vaccine_code: CodeableConcept,

    /// The patient who received the immunisation — by NHI (required).
    pub patient: Reference,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<Reference>,

    /// When it was administered (`occurrence[x]` as a dateTime). One of `occurrence*` is required.
    #[serde(rename = "occurrenceDateTime", skip_serializing_if = "Option::is_none")]
    pub occurrence_date_time: Option<String>,

    /// When it was administered, as free text (`occurrence[x]` as a string), e.g. "approx 2019".
    #[serde(rename = "occurrenceString", skip_serializing_if = "Option::is_none")]
    pub occurrence_string: Option<String>,

    /// When the event was recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded: Option<String>,

    /// Whether the data was captured from the primary source (the administering provider).
    #[serde(rename = "primarySource", skip_serializing_if = "Option::is_none")]
    pub primary_source: Option<bool>,

    /// The facility where it was administered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Reference>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<Reference>,

    /// Vaccine batch number.
    #[serde(rename = "lotNumber", skip_serializing_if = "Option::is_none")]
    pub lot_number: Option<String>,

    /// Vaccine expiry date (`YYYY-MM-DD`).
    #[serde(rename = "expirationDate", skip_serializing_if = "Option::is_none")]
    pub expiration_date: Option<String>,

    /// Body site of administration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<CodeableConcept>,

    /// Route of administration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<CodeableConcept>,

    #[serde(rename = "doseQuantity", skip_serializing_if = "Option::is_none")]
    pub dose_quantity: Option<Quantity>,

    /// Who performed the event (the vaccinator, by role).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub performer: Vec<Performer>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub note: Vec<Annotation>,

    #[serde(rename = "reasonCode", default, skip_serializing_if = "Vec::is_empty")]
    pub reason_code: Vec<CodeableConcept>,

    #[serde(
        rename = "protocolApplied",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub protocol_applied: Vec<ProtocolApplied>,
}

/// Fixed-value discriminant so we always emit `"resourceType": "Immunization"`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ResourceType {
    Immunization,
}

/// A party that performed the immunisation and the function they played (e.g. the administering
/// vaccinator vs. the ordering provider).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Performer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<CodeableConcept>,
    pub actor: Reference,
}

/// The protocol under which the dose was given — the target disease(s) and dose number in the series.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProtocolApplied {
    #[serde(
        rename = "targetDisease",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub target_disease: Vec<CodeableConcept>,
    /// `doseNumber[x]` as a positive integer.
    #[serde(
        rename = "doseNumberPositiveInt",
        skip_serializing_if = "Option::is_none"
    )]
    pub dose_number_positive_int: Option<u32>,
    /// `doseNumber[x]` as a string (e.g. "Booster").
    #[serde(rename = "doseNumberString", skip_serializing_if = "Option::is_none")]
    pub dose_number_string: Option<String>,
}

impl Immunization {
    /// A minimal valid event: the FHIR-required `status`, `vaccineCode`, and `patient`. Callers set the
    /// occurrence and the rest via field assignment.
    pub fn new(
        status: impl Into<String>,
        vaccine_code: CodeableConcept,
        patient: Reference,
    ) -> Self {
        Self {
            resource_type: ResourceType::Immunization,
            id: None,
            identifier: Vec::new(),
            status: status.into(),
            status_reason: None,
            vaccine_code,
            patient,
            encounter: None,
            occurrence_date_time: None,
            occurrence_string: None,
            recorded: None,
            primary_source: None,
            location: None,
            manufacturer: None,
            lot_number: None,
            expiration_date: None,
            site: None,
            route: None,
            dose_quantity: None,
            performer: Vec::new(),
            note: Vec::new(),
            reason_code: Vec::new(),
            protocol_applied: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatype::Coding;
    use crate::systems;
    use serde_json::{Value, json};

    #[test]
    fn serializes_with_fixed_resource_type_and_camelcase() {
        let imm = {
            let mut i = Immunization::new(
                "completed",
                CodeableConcept::coded(
                    Coding::new("http://snomed.info/sct", "836508001")
                        .with_display("Influenza vaccine"),
                ),
                Reference::by_identifier(
                    "Patient",
                    Identifier {
                        system: systems::NHI.to_string(),
                        value: "ZZZ0016".to_string(),
                    },
                ),
            );
            i.occurrence_date_time = Some("2026-04-01T09:30:00+13:00".to_string());
            i.lot_number = Some("AB1234".to_string());
            i.primary_source = Some(true);
            i
        };
        let v = serde_json::to_value(&imm).expect("serialize");
        assert_eq!(v["resourceType"], "Immunization");
        assert_eq!(v["status"], "completed");
        assert_eq!(v["vaccineCode"]["coding"][0]["code"], "836508001");
        assert_eq!(v["patient"]["identifier"]["system"], systems::NHI);
        assert_eq!(v["patient"]["identifier"]["value"], "ZZZ0016");
        assert_eq!(v["occurrenceDateTime"], "2026-04-01T09:30:00+13:00");
        assert_eq!(v["lotNumber"], "AB1234");
        assert_eq!(v["primarySource"], true);
        // Unset optionals and empty collections are omitted.
        assert!(v.get("statusReason").is_none());
        assert!(v.get("note").is_none());
        assert!(v.get("occurrenceString").is_none());
    }

    #[test]
    fn deserializes_an_air_shaped_event() {
        let body: Value = json!({
            "resourceType": "Immunization",
            "id": "air-evt-123",
            "status": "completed",
            "vaccineCode": { "coding": [
                { "system": "http://snomed.info/sct", "code": "836508001", "display": "Influenza vaccine" }
            ]},
            "patient": { "type": "Patient", "identifier": {
                "system": systems::NHI, "value": "ZZZ0016"
            }},
            "occurrenceDateTime": "2026-04-01T09:30:00+13:00",
            "primarySource": true,
            "lotNumber": "AB1234",
            "route": { "coding": [ { "system": "http://snomed.info/sct", "code": "78421000", "display": "Intramuscular route" } ]},
            "performer": [ { "actor": { "type": "Practitioner", "identifier": {
                "system": systems::HPI_CPN, "value": "99ZZZZ"
            }}}],
            "protocolApplied": [ { "targetDisease": [
                { "coding": [ { "system": "http://snomed.info/sct", "code": "6142004" } ] }
            ], "doseNumberPositiveInt": 1 } ]
        });
        let imm: Immunization = serde_json::from_value(body).expect("deserialize");
        assert_eq!(imm.id.as_deref(), Some("air-evt-123"));
        assert_eq!(imm.status, "completed");
        assert_eq!(
            imm.vaccine_code.coding[0].code.as_deref(),
            Some("836508001")
        );
        assert_eq!(imm.patient.identifier.expect("nhi").value, "ZZZ0016");
        assert_eq!(imm.performer.len(), 1);
        assert_eq!(
            imm.performer[0]
                .actor
                .identifier
                .as_ref()
                .expect("cpn")
                .value,
            "99ZZZZ"
        );
        assert_eq!(imm.protocol_applied[0].dose_number_positive_int, Some(1));
    }
}

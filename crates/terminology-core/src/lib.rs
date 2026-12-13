//! Pure clinical-terminology domain for the 0 suite.
//!
//! The vocabulary and the FHIR R4 wire-format rules a terminology server speaks — SNOMED CT (NZ
//! edition), LOINC, NZULM and the READ-v2→SNOMED maps — with no persistence, transport or platform
//! dependency. A consuming app's adapter implements the live HTTP client (e.g. Snowstorm / the NZ
//! Health Terminology Service) over a `TerminologyProvider` seam it owns, using the [`parse`] helpers
//! here to turn responses into [`Coding`]/[`Concept`], and the offline [`extract`] layer for the
//! natural-language step a terminology server does not provide.

pub mod extract;
pub mod parse;

use serde::{Deserialize, Serialize};

/// Known code systems (FHIR `system` URIs where applicable).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeSystem {
    Snomed,
    /// READ v2 (legacy classification codes — migrated to SNOMED).
    ReadV2,
    Loinc,
    /// NZ Universal List of Medicines.
    Nzulm,
}

impl CodeSystem {
    pub fn uri(self) -> &'static str {
        match self {
            CodeSystem::Snomed => "http://snomed.info/sct",
            // The canonical HNZ uses for READ v2 (its read-snomed-map ConceptMap is keyed on this).
            CodeSystem::ReadV2 => "http://read.info/readv2",
            CodeSystem::Loinc => "http://loinc.org",
            CodeSystem::Nzulm => "https://standards.digital.health.nz/ns/nzulm",
        }
    }

    /// Map a FHIR `system` URI back to a [`CodeSystem`], or `None` if it isn't one we model. Used to
    /// tag `$expand` results by the system the server actually returned — e.g. a medicines search
    /// (`Nzulm` scope) returns SNOMED-CT codes, because NZ medicines (NZMT) are a SNOMED extension.
    pub fn from_uri(uri: &str) -> Option<CodeSystem> {
        match uri {
            "http://snomed.info/sct" => Some(CodeSystem::Snomed),
            "http://read.info/readv2" => Some(CodeSystem::ReadV2),
            "http://loinc.org" => Some(CodeSystem::Loinc),
            "https://standards.digital.health.nz/ns/nzulm" => Some(CodeSystem::Nzulm),
            _ => None,
        }
    }
}

/// A single coding — a `system` + `code` + human `display`. Maps to FHIR `Coding` at the boundary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coding {
    pub system: CodeSystem,
    pub code: String,
    pub display: String,
}

/// A concept from a value-set expansion, with the `system` as an open FHIR URI. Unlike [`Coding`] (which
/// is typed to the clinical [`CodeSystem`]s), a `Concept` can carry any NZHTS system — ethnicity, iwi,
/// DSM-IV, immunisations — so the [`ValueSetBinding`] search works across the whole catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concept {
    pub system: String,
    pub code: String,
    pub display: String,
}

/// A named value-set the UI searches against — a clinically/administratively meaningful set, decoupled
/// from [`CodeSystem`] because several are *subsets* of SNOMED (ECL/reference sets) or NZ-specific code
/// systems. Each resolves to a FHIR `$expand` URL ([`ValueSetBinding::expand_url`]); every binding below
/// is verified reachable on the HNZ terminology server (2026-10-27).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ValueSetBinding {
    /// SNOMED clinical findings (`< 404684003`).
    Conditions,
    /// SNOMED procedures (`< 71388002`).
    Procedures,
    /// NZ medicines at the prescribable MPUU level (NZMT; a SNOMED ECL).
    Medicines,
    /// Laboratory / clinical observations (LOINC).
    LabObservations,
    /// Smoking status (SNOMED NZ reference set).
    SmokingStatus,
    /// Vaping status (SNOMED NZ reference set).
    VapingStatus,
    /// Ethnicity, level-4 (NZ standard).
    Ethnicity,
    /// Iwi affiliation (NZ standard).
    Iwi,
    /// Gender, NZ standard classification.
    Gender,
    /// Language (ISO 639-3).
    Language,
    /// District Health Board / health district.
    Dhb,
    /// Immunisation / vaccine product (AIR).
    Immunisation,
    /// Relationship type (99NZREL) — feeds the person-graph.
    Relationship,
    /// DSM-IV mental-health classification.
    DsmIv,
}

impl ValueSetBinding {
    /// The FHIR value-set URL to `$expand` for this binding (implicit VS / named VS / ECL / NZ refset).
    /// Passed unencoded; the HTTP client percent-encodes it.
    pub fn expand_url(self) -> &'static str {
        match self {
            // SNOMED subsets selected by ECL — scoped so e.g. conditions exclude procedures/findings-of.
            ValueSetBinding::Conditions => "http://snomed.info/sct?fhir_vs=ecl/< 404684003",
            ValueSetBinding::Procedures => "http://snomed.info/sct?fhir_vs=ecl/< 71388002",
            // Prescribable medicines: medicinal products that have a manufactured dose form (MPUU level).
            ValueSetBinding::Medicines => {
                "http://snomed.info/sct?fhir_vs=ecl/< 763158003 : 411116001 = *"
            }
            ValueSetBinding::LabObservations => "http://loinc.org/vs",
            // SNOMED NZ-edition reference sets (module 21000210109).
            ValueSetBinding::SmokingStatus => {
                "http://snomed.info/sct/21000210109?fhir_vs=refset/72741000210106"
            }
            ValueSetBinding::VapingStatus => {
                "http://snomed.info/sct/21000210109?fhir_vs=refset/72721000210100"
            }
            // Named NZ value sets.
            ValueSetBinding::Ethnicity => {
                "https://nzhts.digital.health.nz/fhir/ValueSet/ethnic-group-level-4-code"
            }
            ValueSetBinding::Iwi => "https://nzhts.digital.health.nz/fhir/ValueSet/iwi-code",
            ValueSetBinding::Gender => {
                "https://nzhts.digital.health.nz/fhir/ValueSet/gender-classification"
            }
            ValueSetBinding::Language => "https://nzhts.digital.health.nz/fhir/ValueSet/iso639-3",
            ValueSetBinding::Dhb => "https://nzhts.digital.health.nz/fhir/ValueSet/dhb-code",
            ValueSetBinding::Immunisation => {
                "https://nzhts.digital.health.nz/fhir/ValueSet/air-vaccine-product-code"
            }
            ValueSetBinding::Relationship => {
                "https://nzhts.digital.health.nz/fhir/ValueSet/99NZREL-Relationship"
            }
            ValueSetBinding::DsmIv => "https://nzhts.digital.health.nz/fhir/ValueSet/dsm-iv",
        }
    }

    /// The stable machine name (the API `binding=` value; `kebab-case`).
    pub fn as_str(self) -> &'static str {
        match self {
            ValueSetBinding::Conditions => "conditions",
            ValueSetBinding::Procedures => "procedures",
            ValueSetBinding::Medicines => "medicines",
            ValueSetBinding::LabObservations => "lab-observations",
            ValueSetBinding::SmokingStatus => "smoking-status",
            ValueSetBinding::VapingStatus => "vaping-status",
            ValueSetBinding::Ethnicity => "ethnicity",
            ValueSetBinding::Iwi => "iwi",
            ValueSetBinding::Gender => "gender",
            ValueSetBinding::Language => "language",
            ValueSetBinding::Dhb => "dhb",
            ValueSetBinding::Immunisation => "immunisation",
            ValueSetBinding::Relationship => "relationship",
            ValueSetBinding::DsmIv => "dsm-iv",
        }
    }

    /// Parse a machine name (as sent by the API) back to a binding.
    pub fn from_name(s: &str) -> Option<ValueSetBinding> {
        Self::ALL.iter().copied().find(|b| b.as_str() == s)
    }

    /// Every binding, for a discovery endpoint / enumeration.
    pub const ALL: [ValueSetBinding; 14] = [
        ValueSetBinding::Conditions,
        ValueSetBinding::Procedures,
        ValueSetBinding::Medicines,
        ValueSetBinding::LabObservations,
        ValueSetBinding::SmokingStatus,
        ValueSetBinding::VapingStatus,
        ValueSetBinding::Ethnicity,
        ValueSetBinding::Iwi,
        ValueSetBinding::Gender,
        ValueSetBinding::Language,
        ValueSetBinding::Dhb,
        ValueSetBinding::Immunisation,
        ValueSetBinding::Relationship,
        ValueSetBinding::DsmIv,
    ];
}

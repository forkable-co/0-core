//! FHIR R4 structs, **boundary only**: FHIR is a wire format, not a storage model, so these serde
//! structs exist purely to serialize/deserialize at the HTTP edge; domain types live elsewhere.
//!
//! This is a hand-rolled slice of each resource (not the full R4 set); it sets the serde conventions
//! (camelCase, skip-none) a generated set would follow. Shared complex datatypes live in [`datatype`].

mod bundle;
mod datatype;
mod immunization;
mod patient;

pub use bundle::{Bundle, BundleEntry};
pub use datatype::{Annotation, CodeableConcept, Coding, Quantity, Reference};
pub use immunization::{Immunization, Performer, ProtocolApplied};
pub use patient::{Address, HumanName, Identifier, Patient};

/// New Zealand identifier systems (URIs) used in `Identifier.system` (Health NZ / HISO). Kept here so
/// every resource references one canonical constant.
pub mod systems {
    /// National Health Index number.
    pub const NHI: &str = "https://standards.digital.health.nz/ns/nhi-id";
    /// Health Provider Index — common person number.
    pub const HPI_CPN: &str = "https://standards.digital.health.nz/ns/hpi-person-id";
    /// Health Provider Index — facility.
    pub const HPI_FACILITY: &str = "https://standards.digital.health.nz/ns/hpi-facility-id";
}

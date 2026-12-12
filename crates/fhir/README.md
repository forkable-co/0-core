# fhir

Hand-rolled [FHIR R4](https://hl7.org/fhir/R4/) wire-format structs for the
[0 suite](https://github.com/forkable-co/0-core). **Boundary-only**: FHIR is a serialization format for
the HTTP edge, not a storage model — domain types live elsewhere.

Pure (serde + serde_json). Serde conventions: `camelCase`, skip-none, fixed `resourceType`.

- `Patient`, `Immunization`, `Bundle` (a hand-rolled slice of each resource, not the full R4 set).
- Shared complex datatypes: `Coding`, `CodeableConcept`, `Reference`, `Quantity`, `Annotation`.
- `systems` — canonical NZ identifier-system URIs (NHI, HPI).

Licensed under MPL-2.0.

# terminology-core

The pure clinical-terminology domain for the
[0 suite](https://github.com/forkable-co/0-core) — the vocabulary and the wire-format rules a FHIR R4
terminology server speaks, with no persistence, transport or platform dependency.

- top-level types — `CodeSystem` (SNOMED CT / LOINC / NZULM / READ v2 and their canonical URIs),
  `Coding` and `Concept` (the typed and open-system results), and `ValueSetBinding` (the named,
  searchable value sets and their `$expand` URLs).
- `parse` — FHIR R4 terminology-operation response parsing: `$expand`, `CodeSystem/$lookup`,
  `ConceptMap/$translate` and `ValueSet/$validate-code` Parameters/ValueSet payloads into the types
  above, plus the implicit-value-set URL rule per code system. All infallible transforms over a
  parsed `serde_json::Value`.
- `extract` — offline lay-language → canonical-search-term extraction from patient free text (the
  natural-language normalisation a terminology server does not provide; holds no codes).

This crate is the vocabulary and the parsing; the live transport — an authenticated FHIR terminology
client (e.g. the NZ Health Terminology Service) implementing a `TerminologyProvider` seam — lives in a
consuming app's **adapter** crate, which depends on this core and owns the HTTP and its error taxonomy.

Licensed under MPL-2.0.

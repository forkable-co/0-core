//! FHIR R4 terminology-operation response parsing — pure transforms from a parsed `serde_json::Value`
//! into this crate's [`Coding`]/[`Concept`] types, plus the implicit-value-set URL rule per code system.
//!
//! These are the wire-format rules a FHIR terminology server (Ontoserver / Snowstorm / the NZ Health
//! Terminology Service) speaks, independent of transport: free-text lookup is
//! `ValueSet/$expand`, validation is `CodeSystem/$lookup`, migration is `ConceptMap/$translate`, and
//! membership is `ValueSet/$validate-code`. A consuming app's adapter performs the HTTP and hands the
//! decoded body here. All functions are infallible (a malformed or empty payload yields empty/`None`).

use serde_json::Value;

use crate::{CodeSystem, Coding, Concept};

/// HNZ's published READ v2 → SNOMED CT ConceptMap (the "Read to SNOMED migration map").
pub const READ_SNOMED_CONCEPTMAP: &str =
    "https://nzhts.digital.health.nz/fhir/ConceptMap/read-snomed-map";

/// The FHIR value-set URL to `$expand` for free-text search in a code system. The `{uri}?fhir_vs`
/// implicit-value-set form is a SNOMED-only convention — LOINC has its own implicit value set, and NZ
/// medicines (NZMT, a SNOMED-CT extension) are selected by an ECL over the medicinal-product hierarchy
/// rather than a whole-system expansion. Verified against the HNZ terminology server (2026-10-27).
pub fn implicit_value_set(system: CodeSystem) -> String {
    match system {
        CodeSystem::Snomed => "http://snomed.info/sct?fhir_vs".to_string(),
        // LOINC's implicit "all of LOINC" value set (not `loinc.org?fhir_vs`, which 404s on HNZ).
        CodeSystem::Loinc => "http://loinc.org/vs".to_string(),
        // Prescribable NZ medicines at the "MPUU" level Medtech's picker uses — generic name + strength
        // + dose form (e.g. "Paracetamol 500 mg oral tablet"). ECL: medicinal products that have a
        // manufactured dose form, which excludes the abstract "product containing…" groupers. Codes
        // come back as SNOMED CT (NZMT is a SNOMED extension); HNZ has no trade/brand products, so this
        // is generic-led. ECL: `< 763158003 |Medicinal product| : 411116001 |Has dose form| = *`.
        CodeSystem::Nzulm => {
            "http://snomed.info/sct?fhir_vs=ecl/< 763158003 : 411116001 = *".to_string()
        }
        // READ v2 is migration-only input, never searched against the live server.
        CodeSystem::ReadV2 => format!("{}?fhir_vs", system.uri()),
    }
}

/// Parse a `$expand` response's `expansion.contains[]` into codings for `system`.
pub fn parse_expansion(body: &Value, system: CodeSystem) -> Vec<Coding> {
    body.get("expansion")
        .and_then(|e| e.get("contains"))
        .and_then(|c| c.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let code = it.get("code")?.as_str()?.to_string();
                    let display = it
                        .get("display")
                        .and_then(|d| d.as_str())
                        .unwrap_or(&code)
                        .to_string();
                    // Tag by the system the server returned, not the one we queried: a medicines
                    // (`Nzulm`) search expands an ECL over SNOMED, so its results are SNOMED-coded.
                    let coding_system = it
                        .get("system")
                        .and_then(|s| s.as_str())
                        .and_then(CodeSystem::from_uri)
                        .unwrap_or(system);
                    Some(Coding {
                        system: coding_system,
                        code,
                        display,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a `$expand` response's `expansion.contains[]` into [`Concept`]s, keeping each item's own system
/// URI (bindings span many systems — ethnicity, DSM-IV, SNOMED …).
pub fn parse_expansion_concepts(body: &Value) -> Vec<Concept> {
    body.get("expansion")
        .and_then(|e| e.get("contains"))
        .and_then(|c| c.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let system = it.get("system")?.as_str()?.to_string();
                    let code = it.get("code")?.as_str()?.to_string();
                    let display = it
                        .get("display")
                        .and_then(|d| d.as_str())
                        .unwrap_or(&code)
                        .to_string();
                    Some(Concept {
                        system,
                        code,
                        display,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a ConceptMap `$translate` Parameters response into the first target SNOMED coding, if the
/// translation succeeded (`result` = true). The target's `display` may be absent in the map → use the code.
pub fn parse_translate(body: &Value) -> Option<Coding> {
    let params = body.get("parameter")?.as_array()?;
    let name_is = |p: &&Value, name: &str| p.get("name").and_then(|n| n.as_str()) == Some(name);
    let ok = params
        .iter()
        .find(|p| name_is(p, "result"))
        .and_then(|p| p.get("valueBoolean"))
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    if !ok {
        return None;
    }
    // The first `match` parameter's `concept` part carries the target coding.
    let concept = params
        .iter()
        .filter(|p| name_is(p, "match"))
        .find_map(|m| {
            m.get("part")?
                .as_array()?
                .iter()
                .find(|pt| name_is(pt, "concept"))
                .and_then(|pt| pt.get("valueCoding"))
        })?;
    let code = concept.get("code")?.as_str()?.to_string();
    let display = concept
        .get("display")
        .and_then(|d| d.as_str())
        .unwrap_or(&code)
        .to_string();
    Some(Coding {
        system: CodeSystem::Snomed,
        code,
        display,
    })
}

/// Parse a `$lookup` Parameters response into a coding (the `display` parameter), if present.
pub fn parse_lookup(body: &Value, system: CodeSystem, code: &str) -> Option<Coding> {
    let params = body.get("parameter")?.as_array()?;
    let display = params
        .iter()
        .find(|p| p.get("name").and_then(|n| n.as_str()) == Some("display"))
        .and_then(|p| p.get("valueString"))
        .and_then(|v| v.as_str())?;
    Some(Coding {
        system,
        code: code.to_string(),
        display: display.to_string(),
    })
}

/// Read the canonical `display` out of a FHIR `$validate-code` Parameters response, if present.
pub fn parse_validate_display(body: &Value) -> Option<String> {
    body.get("parameter")
        .and_then(Value::as_array)?
        .iter()
        .find(|p| p.get("name").and_then(Value::as_str) == Some("display"))
        .and_then(|p| p.get("valueString"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Read the `result` boolean out of a FHIR `$validate-code` Parameters response (default false).
pub fn parse_validate_result(body: &Value) -> bool {
    body.get("parameter")
        .and_then(Value::as_array)
        .map(|params| {
            params.iter().any(|p| {
                p.get("name").and_then(Value::as_str) == Some("result")
                    && p.get("valueBoolean").and_then(Value::as_bool) == Some(true)
            })
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_validate_code_result() {
        let yes: Value = serde_json::from_str(
            r#"{"resourceType":"Parameters","parameter":[{"name":"result","valueBoolean":true}]}"#,
        )
        .expect("json");
        assert!(parse_validate_result(&yes));
        let no: Value = serde_json::from_str(
            r#"{"resourceType":"Parameters","parameter":[{"name":"result","valueBoolean":false}]}"#,
        )
        .expect("json");
        assert!(!parse_validate_result(&no));
        let empty: Value = serde_json::from_str(r#"{"resourceType":"Parameters"}"#).expect("json");
        assert!(!parse_validate_result(&empty));
    }

    #[test]
    fn parses_an_expand_response() {
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"ValueSet","expansion":{"contains":[
                {"system":"http://snomed.info/sct","code":"73211009","display":"Diabetes mellitus"},
                {"system":"http://snomed.info/sct","code":"44054006","display":"Type 2 diabetes mellitus"}
            ]}}"#,
        )
        .expect("json");
        let codings = parse_expansion(&body, CodeSystem::Snomed);
        assert_eq!(codings.len(), 2);
        assert_eq!(codings[0].code, "73211009");
        assert_eq!(codings[1].display, "Type 2 diabetes mellitus");
    }

    #[test]
    fn expand_without_contains_is_empty_not_an_error() {
        let body: Value =
            serde_json::from_str(r#"{"resourceType":"ValueSet","expansion":{}}"#).expect("json");
        assert!(parse_expansion(&body, CodeSystem::Snomed).is_empty());
    }

    #[test]
    fn value_set_urls_are_per_system() {
        // SNOMED keeps the implicit-VS form; LOINC has its own; NZ medicines use a SNOMED ECL.
        assert_eq!(
            implicit_value_set(CodeSystem::Snomed),
            "http://snomed.info/sct?fhir_vs"
        );
        assert_eq!(implicit_value_set(CodeSystem::Loinc), "http://loinc.org/vs");
        assert!(
            implicit_value_set(CodeSystem::Nzulm).contains("ecl/"),
            "medicines search is an ECL expand"
        );
    }

    #[test]
    fn medicines_search_results_are_tagged_snomed_not_nzulm() {
        // A `Nzulm` (medicines) search expands an ECL over SNOMED, so the server returns SNOMED codes;
        // each coding must be tagged by the system the server gave, not the queried scope.
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"ValueSet","expansion":{"contains":[
                {"system":"http://snomed.info/sct","code":"322236009","display":"Paracetamol 500 mg oral tablet"}
            ]}}"#,
        )
        .expect("json");
        let codings = parse_expansion(&body, CodeSystem::Nzulm);
        assert_eq!(codings.len(), 1);
        assert_eq!(
            codings[0].system,
            CodeSystem::Snomed,
            "NZMT codes are SNOMED CT"
        );
        assert_eq!(codings[0].code, "322236009");
    }

    #[test]
    fn parses_expansion_concepts_keep_their_own_system() {
        // A binding expansion can mix systems; each Concept keeps the item's own system URI.
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"ValueSet","expansion":{"contains":[
                {"system":"https://standards.digital.health.nz/ns/ethnic-group-level-4-code","code":"21111","display":"Māori"},
                {"system":"https://standards.digital.health.nz/ns/dsm-iv","code":"296.30","display":"Depressive Disorder NOS"}
            ]}}"#,
        )
        .expect("json");
        let concepts = parse_expansion_concepts(&body);
        assert_eq!(concepts.len(), 2);
        assert_eq!(
            concepts[0].system,
            "https://standards.digital.health.nz/ns/ethnic-group-level-4-code"
        );
        assert_eq!(concepts[0].display, "Māori");
        assert!(concepts[1].system.ends_with("/dsm-iv"));
    }

    #[test]
    fn binding_names_round_trip_and_resolve_a_url() {
        use crate::ValueSetBinding;
        for b in ValueSetBinding::ALL {
            assert_eq!(ValueSetBinding::from_name(b.as_str()), Some(b));
            assert!(
                b.expand_url().starts_with("http"),
                "{} has an expand url",
                b.as_str()
            );
        }
        assert_eq!(ValueSetBinding::from_name("not-a-binding"), None);
    }

    #[test]
    fn parses_a_lookup_display() {
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"Parameters","parameter":[
                {"name":"name","valueString":"SNOMED CT"},
                {"name":"display","valueString":"Hypertension"}
            ]}"#,
        )
        .expect("json");
        let coding = parse_lookup(&body, CodeSystem::Snomed, "38341003").expect("coding");
        assert_eq!(coding.display, "Hypertension");
        assert_eq!(coding.code, "38341003");
    }

    #[test]
    fn parses_a_translate_match() {
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"Parameters","parameter":[
                {"name":"result","valueBoolean":true},
                {"name":"match","part":[
                    {"name":"equivalence","valueCode":"equivalent"},
                    {"name":"concept","valueCoding":{"system":"http://snomed.info/sct","code":"735128000","display":"Ex-smoking for less than 1 year"}}
                ]}
            ]}"#,
        )
        .expect("json");
        let c = parse_translate(&body).expect("mapped");
        assert_eq!(c.system, CodeSystem::Snomed);
        assert_eq!(c.code, "735128000");
        assert_eq!(c.display, "Ex-smoking for less than 1 year");
    }

    #[test]
    fn translate_result_false_is_none() {
        let body: Value = serde_json::from_str(
            r#"{"resourceType":"Parameters","parameter":[{"name":"result","valueBoolean":false}]}"#,
        )
        .expect("json");
        assert!(parse_translate(&body).is_none());
    }
}

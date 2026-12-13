//! Lay-language concept extraction from patient free text — "flag a concept from a note".
//!
//! This is the thin natural-language layer that a terminology server does **not** provide: it turns
//! everyday phrasing in a patient's note ("I've been feeling really down", "my partner hit me", "I'm so
//! lonely") into a **canonical search term**. The actual term → coded concept step is done by the
//! terminology seam (a `search` over the **NZHTS** FHIR terminology server when configured, the offline
//! curated set otherwise) — so the SNOMED **code and display come from the terminology authority, never
//! hardcoded here**.
//!
//! A flag is a suggestion for the clinician to confirm, never a diagnosis; it runs server-side on
//! consented data only, and the patient never sees codes.

/// A curated trigger: if any `patterns` substring appears (case-insensitively) in a note, the note yields
/// the canonical `query`, which the terminology seam resolves to a concept. The lexicon is deliberately
/// small and auditable — the NL normalisation a terminology server can't do — and holds **no codes**.
struct Trigger {
    patterns: &'static [&'static str],
    query: &'static str,
}

const TRIGGERS: &[Trigger] = &[
    Trigger {
        patterns: &[
            "depress",
            "really down",
            "feeling down",
            "hopeless",
            "no point anymore",
        ],
        query: "depressive disorder",
    },
    Trigger {
        patterns: &[
            "anxious",
            "anxiety",
            "panic",
            "on edge",
            "can't stop worrying",
        ],
        query: "anxiety",
    },
    // No distinct "loneliness" SNOMED concept; the subjective experience maps to the established finding.
    Trigger {
        patterns: &[
            "lonely",
            "loneliness",
            "isolat",
            "no one to talk",
            "all alone",
            "so alone",
        ],
        query: "social isolation",
    },
    Trigger {
        patterns: &[
            "family violence",
            "domestic violence",
            "hit me",
            "hits me",
            "hurt me",
            "abused",
            "afraid of my partner",
            "afraid of him",
            "afraid of her",
        ],
        query: "victim of abuse",
    },
];

/// A candidate concept detected in a note: the canonical `query` to resolve against the terminology seam
/// (NZHTS / curated set) and the note snippet that triggered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateTerm {
    pub query: &'static str,
    pub snippet: String,
}

/// Scan one note's free text for candidate concepts. Deduplicates by query (first match wins) and
/// attaches a short snippet. Pure + offline — the caller resolves each `query` to a real coded concept
/// via the terminology seam and surfaces it to the clinician as unconfirmed.
pub fn candidate_terms(text: &str) -> Vec<CandidateTerm> {
    let hay = text.to_lowercase();
    let snippet = snippet_of(text);
    let mut out: Vec<CandidateTerm> = Vec::new();
    for t in TRIGGERS {
        let already = out.iter().any(|c| c.query == t.query);
        if !already && t.patterns.iter().any(|p| hay.contains(p)) {
            out.push(CandidateTerm {
                query: t.query,
                snippet: snippet.clone(),
            });
        }
    }
    out
}

/// A short, display-safe snippet of the source note (≤120 chars).
fn snippet_of(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() <= 120 {
        t.to_string()
    } else {
        let s: String = t.chars().take(117).collect();
        format!("{s}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_low_mood_to_a_search_term() {
        let f = candidate_terms("Honestly I've been feeling really depressed the last few weeks");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].query, "depressive disorder");
        assert!(f[0].snippet.contains("depressed"));
    }

    #[test]
    fn maps_loneliness_to_social_isolation() {
        let f = candidate_terms("I'm so lonely, there's no one to talk to");
        assert_eq!(f[0].query, "social isolation");
    }

    #[test]
    fn maps_abuse() {
        let f = candidate_terms("my partner hit me again last night");
        assert_eq!(f[0].query, "victim of abuse");
    }

    #[test]
    fn dedupes_by_query() {
        let f = candidate_terms("feeling down and so depressed, no point anymore");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].query, "depressive disorder");
    }

    #[test]
    fn multiple_distinct_concepts() {
        let f = candidate_terms("anxious all the time and completely isolated");
        let qs: Vec<&str> = f.iter().map(|c| c.query).collect();
        assert!(qs.contains(&"anxiety") && qs.contains(&"social isolation"));
    }

    #[test]
    fn no_flag_for_benign_text() {
        assert!(candidate_terms("went for a long run this morning, felt great").is_empty());
    }
}

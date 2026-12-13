//! The triage / allocation-list rules engine. **Pure**: given a practice's **rules** (reference data,
//! authored per tenant) and a request's **facts** (assembled by the caller from the longitudinal
//! record + structured intake), plus the **clinical-urgency floor** computed by the [`crate::floor`]
//! layer, it produces a ranked, *explained* priority. No I/O, no clock — exhaustively testable, exactly
//! like `subsidy` and `clinical-safety`.
//!
//! ## Design guarantees enforced by the type system (not by the rule author)
//!
//! Two of the report's hard equity rules are impossible to violate here, by construction:
//!
//! 1. **No deprioritisation.** There is no `LowerPriority` / `Deprioritise` effect — a practice rule
//!    can only *raise* a request's priority or *escalate* its band upward. This makes the no-show /
//!    deprivation "back-of-the-queue" trap (the inverse-care-law failure mode) unrepresentable.
//! 2. **No forbidden need-proxies.** [`RequestFacts`] deliberately carries **no** cost, billing,
//!    utilisation, or attendance/no-show fields, so a rule cannot key priority off ability-to-pay or
//!    past contact (the Obermeyer label-bias trap). No-show risk belongs in *supportive* interventions
//!    (reminders, transport, shorter waits), never in the priority score — a separate concern.
//!
//! The [`crate::floor`]-assigned band is a lower bound: [`evaluate`] starts every request at its floor
//! and rules may only move it up, so a red-flag request can never be ranked below its clinical urgency.

use std::collections::HashSet;

/// The clinical-urgency band. This is the **system-owned floor**: [`crate::floor`] assigns the minimum
/// band from red-flag detection, and practice rules may only escalate it upward (never below).
/// Ordered so `max` gives "the more urgent of the two".
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum UrgencyBand {
    /// Routine booking.
    Routine = 0,
    /// Should be seen/managed soon (days).
    Soon = 1,
    /// Same-day assessment (phone or in person).
    SameDay = 2,
    /// Red-flag: bypasses the allocation list entirely (999 / ED / acute pathway).
    Emergency = 3,
}

impl UrgencyBand {
    /// Parse the stored `snake_case` band text (see the `min_band` CHECK in migration 0063).
    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "routine" => Some(Self::Routine),
            "soon" => Some(Self::Soon),
            "same_day" => Some(Self::SameDay),
            "emergency" => Some(Self::Emergency),
            _ => None,
        }
    }

    /// The `snake_case` band text for storage — the inverse of [`UrgencyBand::from_db`], matching the
    /// `min_band` / `band` CHECK constraints in migration 0063.
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Routine => "routine",
            Self::Soon => "soon",
            Self::SameDay => "same_day",
            Self::Emergency => "emergency",
        }
    }
}

/// A suggested consultation mode. **Advisory only** — the clinician working the list decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsultMode {
    Message,
    Phone,
    Video,
    InPerson,
}

/// A request's facts, assembled by the caller from the clinical record, the patient capability, the
/// `proactive` care-gaps, and the structured intake (free-text/voice parsed into codes by the LLM
/// intake step — see the report §7.4). See the module docs for what this type deliberately omits.
#[derive(Clone, Debug, Default)]
pub struct RequestFacts {
    pub age_years: u32,
    /// Problem-list condition codes (SNOMED).
    pub condition_codes: HashSet<String>,
    /// Presenting-complaint codes extracted from the request at intake.
    pub presenting_codes: HashSet<String>,
    /// Area deprivation decile, 1..=10 (NZDep; 10 = most deprived). `None` if unknown.
    pub deprivation_decile: Option<u8>,
    /// Open `proactive` care-gap rule codes for this patient — the inverse-care-law signal.
    pub open_care_gaps: HashSet<String>,
    /// Days since last clinical contact. High need + long gap = the "surface this patient" signature.
    pub days_since_last_contact: Option<i64>,
    /// Concepts this request's problem list **subsumes under** (SNOMED `<< concept`), resolved by the
    /// caller via the terminology service *before* evaluation — so the engine stays pure (no I/O). A
    /// [`Condition::HasConditionDescendants`] matches when its concept is in here. Kept separate from
    /// [`Self::condition_codes`] so an *exact* [`Condition::HasCondition`] never matches a patient who
    /// only holds a more-specific descendant.
    pub matched_concepts: HashSet<String>,
}

/// What a practice rule tests against a request's facts. Composable via [`Condition::All`]/[`Condition::Any`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    /// Problem-list contains this **exact** condition code.
    HasCondition(String),
    /// Problem list contains this concept **or any of its descendants** (SNOMED `<< code`). Subsumption
    /// is resolved by the caller into [`RequestFacts::matched_concepts`] (the engine does no terminology
    /// I/O); authoring picks the concept and toggles "include children" to choose this over `HasCondition`.
    HasConditionDescendants(String),
    /// Intake extracted this presenting-complaint code.
    PresentingCode(String),
    /// Patient is at least this age.
    AgeAtLeast(u32),
    /// Patient is at most this age.
    AgeAtMost(u32),
    /// Deprivation decile at least this (e.g. `>= 9` for the most-deprived two deciles).
    DeprivationAtLeast(u8),
    /// The patient has at least one open care-gap.
    HasOpenCareGap,
    /// No clinical contact for at least this many days.
    NoContactForDays(i64),
    /// All sub-conditions hold.
    All(Vec<Condition>),
    /// Any sub-condition holds.
    Any(Vec<Condition>),
}

impl Condition {
    /// Collect the distinct concept codes this tree references via [`Condition::HasConditionDescendants`]
    /// — exactly what the caller must resolve by SNOMED subsumption into
    /// [`RequestFacts::matched_concepts`] before calling [`evaluate`]. Pure (no I/O).
    pub fn collect_descendant_concepts<'a>(&'a self, out: &mut HashSet<&'a str>) {
        match self {
            Condition::HasConditionDescendants(c) => {
                out.insert(c.as_str());
            }
            Condition::All(cs) | Condition::Any(cs) => {
                cs.iter().for_each(|c| c.collect_descendant_concepts(out));
            }
            _ => {}
        }
    }
}

/// What a fired rule does. Deliberately a **safe, closed set** — note the absence of any effect that
/// lowers priority, auto-books, or auto-defers (see module docs).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Raise the ranking score within the band by this many points (clamped to be non-negative).
    RaisePriority(u32),
    /// Escalate the urgency band upward to at least `target` (never lowers it).
    EscalateTo(UrgencyBand),
    /// Flag the request for proactive outreach (e.g. practice-initiated contact).
    FlagForOutreach,
    /// Suggest a consultation mode (advisory).
    SuggestMode(ConsultMode),
    /// Route to a named service/clinician (advisory, e.g. "healthline", "usual-gp").
    Route(String),
}

/// A triage rule (reference data — authored per tenant, versioned, never code). (De)serializable so a
/// candidate set can be posted to the simulate-before-activate preview and round-tripped through storage.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Rule {
    pub code: String,
    pub description: String,
    pub when: Condition,
    pub then: Vec<Effect>,
    /// Monotonic version for lineage / audit / drift monitoring (see report §7.3).
    pub version: u32,
}

/// One rule that fired, for the explanation / audit trail / Māori-data-sovereignty lineage.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Fired {
    pub rule_code: String,
    pub rule_version: u32,
    pub description: String,
}

/// The engine's output for one request: the floor-respecting band, a within-band ranking score, the
/// advisory suggestions, and the full explanation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Prioritised {
    pub band: UrgencyBand,
    pub priority_score: u32,
    pub flagged_for_outreach: bool,
    pub suggested_mode: Option<ConsultMode>,
    pub routed_to: Option<String>,
    /// Every rule that fired, in evaluation order — the "why this ranked here" answer.
    pub explanation: Vec<Fired>,
}

fn matches(cond: &Condition, facts: &RequestFacts) -> bool {
    match cond {
        Condition::HasCondition(c) => facts.condition_codes.contains(c),
        Condition::HasConditionDescendants(c) => facts.matched_concepts.contains(c),
        Condition::PresentingCode(c) => facts.presenting_codes.contains(c),
        Condition::AgeAtLeast(a) => facts.age_years >= *a,
        Condition::AgeAtMost(a) => facts.age_years <= *a,
        Condition::DeprivationAtLeast(d) => facts.deprivation_decile.is_some_and(|x| x >= *d),
        Condition::HasOpenCareGap => !facts.open_care_gaps.is_empty(),
        Condition::NoContactForDays(n) => facts.days_since_last_contact.is_some_and(|x| x >= *n),
        Condition::All(cs) => cs.iter().all(|c| matches(c, facts)),
        Condition::Any(cs) => cs.iter().any(|c| matches(c, facts)),
    }
}

/// Evaluate a practice's `rules` against a request's `facts`, starting from the system-owned `floor`.
/// Pure and deterministic. Rules may only raise priority or escalate the band upward; the result's
/// band is always `>= floor`.
pub fn evaluate(rules: &[Rule], facts: &RequestFacts, floor: UrgencyBand) -> Prioritised {
    let mut out = Prioritised {
        band: floor,
        priority_score: 0,
        flagged_for_outreach: false,
        suggested_mode: None,
        routed_to: None,
        explanation: Vec::new(),
    };

    for rule in rules {
        if !matches(&rule.when, facts) {
            continue;
        }
        out.explanation.push(Fired {
            rule_code: rule.code.clone(),
            rule_version: rule.version,
            description: rule.description.clone(),
        });
        for effect in &rule.then {
            match effect {
                Effect::RaisePriority(n) => {
                    out.priority_score = out.priority_score.saturating_add(*n)
                }
                // `max` guarantees the floor can never be lowered, only escalated.
                Effect::EscalateTo(b) => out.band = out.band.max(*b),
                Effect::FlagForOutreach => out.flagged_for_outreach = true,
                // Last writer wins for the advisory suggestions; rule order is the practice's choice.
                Effect::SuggestMode(m) => out.suggested_mode = Some(*m),
                Effect::Route(to) => out.routed_to = Some(to.clone()),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> RequestFacts {
        RequestFacts {
            age_years: 40,
            ..Default::default()
        }
    }

    fn rule(code: &str, when: Condition, then: Vec<Effect>) -> Rule {
        Rule {
            code: code.into(),
            description: format!("rule {code}"),
            when,
            then,
            version: 1,
        }
    }

    #[test]
    fn floor_is_the_starting_band() {
        let out = evaluate(&[], &facts(), UrgencyBand::SameDay);
        assert_eq!(out.band, UrgencyBand::SameDay);
        assert!(out.explanation.is_empty());
    }

    #[test]
    fn a_rule_cannot_lower_the_floor_only_raise_it() {
        // The rule tries to escalate "down" to Routine, but the floor is SameDay — it stays SameDay.
        let rules = [rule(
            "TRY-LOWER",
            Condition::AgeAtLeast(18),
            vec![Effect::EscalateTo(UrgencyBand::Routine)],
        )];
        let out = evaluate(&rules, &facts(), UrgencyBand::SameDay);
        assert_eq!(out.band, UrgencyBand::SameDay);
    }

    #[test]
    fn a_rule_can_escalate_the_band_upward() {
        let rules = [rule(
            "PREGNANT-BLEED",
            Condition::PresentingCode("PV-BLEED".into()),
            vec![Effect::EscalateTo(UrgencyBand::SameDay)],
        )];
        let mut f = facts();
        f.presenting_codes.insert("PV-BLEED".into());
        let out = evaluate(&rules, &f, UrgencyBand::Routine);
        assert_eq!(out.band, UrgencyBand::SameDay);
    }

    #[test]
    fn raise_priority_accumulates_and_explains() {
        let rules = [
            rule(
                "DEP",
                Condition::DeprivationAtLeast(9),
                vec![Effect::RaisePriority(20)],
            ),
            rule(
                "GAP",
                Condition::HasOpenCareGap,
                vec![Effect::RaisePriority(10), Effect::FlagForOutreach],
            ),
        ];
        let mut f = facts();
        f.deprivation_decile = Some(10);
        f.open_care_gaps.insert("DM-HBA1C".into());
        let out = evaluate(&rules, &f, UrgencyBand::Routine);
        assert_eq!(out.priority_score, 30);
        assert!(out.flagged_for_outreach);
        assert_eq!(out.explanation.len(), 2);
        assert_eq!(out.explanation[0].rule_code, "DEP");
    }

    #[test]
    fn inverse_care_law_signature_high_need_low_contact() {
        // The patient we most want to surface: an open care-gap AND no contact for a long time.
        let rules = [rule(
            "SURFACE-DISENGAGED",
            Condition::All(vec![
                Condition::HasOpenCareGap,
                Condition::NoContactForDays(365),
            ]),
            vec![Effect::RaisePriority(50), Effect::FlagForOutreach],
        )];
        let mut f = facts();
        f.open_care_gaps.insert("CVD-RISK".into());
        f.days_since_last_contact = Some(400);
        let out = evaluate(&rules, &f, UrgencyBand::Routine);
        assert_eq!(out.priority_score, 50);
        assert!(out.flagged_for_outreach);
    }

    #[test]
    fn non_matching_rule_does_not_fire() {
        let rules = [rule(
            "DEP",
            Condition::DeprivationAtLeast(9),
            vec![Effect::RaisePriority(20)],
        )];
        let mut f = facts();
        f.deprivation_decile = Some(3);
        let out = evaluate(&rules, &f, UrgencyBand::Routine);
        assert_eq!(out.priority_score, 0);
        assert!(out.explanation.is_empty());
    }

    #[test]
    fn any_and_all_compose() {
        let when = Condition::Any(vec![
            Condition::HasCondition("73211009".into()),
            Condition::All(vec![
                Condition::AgeAtLeast(65),
                Condition::PresentingCode("FALL".into()),
            ]),
        ]);
        let rules = [rule("COMPLEX", when, vec![Effect::RaisePriority(5)])];
        let mut f = facts();
        f.age_years = 70;
        f.presenting_codes.insert("FALL".into());
        assert_eq!(evaluate(&rules, &f, UrgencyBand::Routine).priority_score, 5);
    }

    #[test]
    fn descendants_condition_matches_only_resolved_concepts() {
        // "<< 363346000 |Malignant neoplastic disease|", resolved by the caller into matched_concepts.
        let rules = [rule(
            "CANCER",
            Condition::HasConditionDescendants("363346000".into()),
            vec![Effect::RaisePriority(20)],
        )];

        // Patient holds a descendant code (lung cancer) but subsumption was NOT resolved → no match:
        // the pure engine does no terminology I/O, it only reads matched_concepts.
        let mut unresolved = facts();
        unresolved.condition_codes.insert("363358000".into());
        assert_eq!(
            evaluate(&rules, &unresolved, UrgencyBand::Routine).priority_score,
            0
        );

        // Caller resolved the subsumption → the rule fires.
        let mut resolved = unresolved.clone();
        resolved.matched_concepts.insert("363346000".into());
        assert_eq!(
            evaluate(&rules, &resolved, UrgencyBand::Routine).priority_score,
            20
        );

        // An EXACT HasCondition for the concept must NOT match a descendant-only patient, even once
        // matched_concepts is populated — no cross-contamination between the two fact namespaces.
        let exact = [rule(
            "CANCER-EXACT",
            Condition::HasCondition("363346000".into()),
            vec![Effect::RaisePriority(20)],
        )];
        assert_eq!(
            evaluate(&exact, &resolved, UrgencyBand::Routine).priority_score,
            0
        );
    }

    #[test]
    fn collect_descendant_concepts_walks_nested_conditions() {
        let when = Condition::All(vec![
            Condition::HasConditionDescendants("A".into()),
            Condition::Any(vec![
                Condition::HasConditionDescendants("B".into()),
                Condition::HasCondition("C".into()), // exact — not a descendant concept
            ]),
        ]);
        let mut out = HashSet::new();
        when.collect_descendant_concepts(&mut out);
        assert_eq!(out, HashSet::from(["A", "B"]));
    }
}

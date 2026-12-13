//! A **starter rule-pack** — a safe, equity-oriented default set a practice can adopt or fork when it
//! first turns the allocation list on, rather than starting from a blank slate (report §7.2). It is
//! ordinary [`crate::engine::Rule`] reference data plus a [`crate::floor`] red-flag set, authored here
//! as pure data so it can be reviewed, versioned and tested like any other rules. Installing it writes
//! per-tenant rows by the consuming app's triage service; a practice then edits, disables
//! or replaces any of it under its own local clinical governance.
//!
//! **Illustrative, not clinically signed off.** The presenting/condition/care-gap codes are placeholder
//! tokens and the red-flag set is a skeleton — both need clinical sign-off before go-live, exactly as
//! [`crate::floor`] warns. What is load-bearing is the *shape*: every rule only raises priority or
//! escalates the band upward, and none keys off cost, utilisation or attendance (the guarantees the
//! [`crate::engine`] type system already enforces).

use crate::engine::{Condition, ConsultMode, Effect, Rule, UrgencyBand};

/// A ready-to-install bundle: the practice-authored [`Rule`]s and the system-owned red-flag floor set
/// (presenting code → the minimum band it forces).
#[derive(Clone, Debug, Default)]
pub struct StarterPack {
    pub rules: Vec<Rule>,
    pub red_flags: Vec<(String, UrgencyBand)>,
}

fn rule(code: &str, description: &str, when: Condition, then: Vec<Effect>) -> Rule {
    Rule {
        code: code.to_string(),
        description: description.to_string(),
        when,
        then,
        version: 1,
    }
}

/// The default NZ general-practice starter pack. Equity-first and conservative: it lifts the signals the
/// research flags (deprivation, open care-gaps, the disengaged-with-need "inverse-care-law" signature,
/// frailty) and escalates a few time-sensitive presentations — never the reverse.
pub fn starter_pack() -> StarterPack {
    StarterPack {
        rules: vec![
            rule(
                "EQUITY-DEPRIVATION",
                "Proportionate universalism: lift requests from the two most-deprived NZDep deciles.",
                Condition::DeprivationAtLeast(9),
                vec![Effect::RaisePriority(15)],
            ),
            rule(
                "SURFACE-DISENGAGED",
                "Inverse-care-law signature: an open care-gap AND no contact for a year — the patient \
                 we most want to surface. Lift hard and flag for proactive outreach.",
                Condition::All(vec![
                    Condition::HasOpenCareGap,
                    Condition::NoContactForDays(365),
                ]),
                vec![Effect::RaisePriority(40), Effect::FlagForOutreach],
            ),
            rule(
                "OPEN-CARE-GAP",
                "Any open proactive care-gap gives a gentle lift (the recall/opportunistic signal).",
                Condition::HasOpenCareGap,
                vec![Effect::RaisePriority(10)],
            ),
            rule(
                "LTC-OVERDUE-REVIEW",
                "A long-term-condition patient (e.g. type-2 diabetes) with an overdue review — lift and \
                 flag so the review is actively arranged, not left to chance.",
                Condition::All(vec![
                    Condition::HasCondition("44054006".to_string()),
                    Condition::HasOpenCareGap,
                ]),
                vec![Effect::RaisePriority(20), Effect::FlagForOutreach],
            ),
            rule(
                "FRAILTY-ELDER-FALL",
                "A fall in a frail older adult (75+) is same-day and best triaged by phone first.",
                Condition::All(vec![
                    Condition::AgeAtLeast(75),
                    Condition::PresentingCode("FALL".to_string()),
                ]),
                vec![
                    Effect::EscalateTo(UrgencyBand::SameDay),
                    Effect::SuggestMode(ConsultMode::Phone),
                ],
            ),
            rule(
                "INFANT-UNWELL",
                "A generally-unwell infant (under 1) below the red-flag fever threshold still warrants \
                 same-day assessment.",
                Condition::All(vec![
                    Condition::AgeAtMost(1),
                    Condition::PresentingCode("UNWELL".to_string()),
                ]),
                vec![Effect::EscalateTo(UrgencyBand::SameDay)],
            ),
            rule(
                "MENTAL-HEALTH-SOON",
                "Low mood without acute risk: seen soon, phone-first, routed to the mental-health team.",
                Condition::PresentingCode("LOW-MOOD".to_string()),
                vec![
                    Effect::EscalateTo(UrgencyBand::Soon),
                    Effect::SuggestMode(ConsultMode::Phone),
                    Effect::Route("mental-health-team".to_string()),
                ],
            ),
            rule(
                "RESP-INFECTION-ELDER",
                "A respiratory infection in an older adult (65+) carries seasonal LRTI risk — seen soon.",
                Condition::All(vec![
                    Condition::AgeAtLeast(65),
                    Condition::PresentingCode("RESP-INFECTION".to_string()),
                ]),
                vec![Effect::EscalateTo(UrgencyBand::Soon)],
            ),
        ],
        // The system-owned floor set. Illustrative placeholder terminology — clinical sign-off required.
        red_flags: vec![
            ("CHEST-PAIN".to_string(), UrgencyBand::Emergency),
            ("STROKE-FAST".to_string(), UrgencyBand::Emergency),
            ("SEVERE-BREATHLESS".to_string(), UrgencyBand::Emergency),
            ("ANAPHYLAXIS".to_string(), UrgencyBand::Emergency),
            ("SUICIDAL-INTENT".to_string(), UrgencyBand::Emergency),
            ("PV-BLEED-PREGNANT".to_string(), UrgencyBand::SameDay),
            ("FEVER-INFANT".to_string(), UrgencyBand::SameDay),
            ("TESTICULAR-PAIN".to_string(), UrgencyBand::SameDay),
            ("SEVERE-ABDO-PAIN".to_string(), UrgencyBand::SameDay),
            ("RED-EYE-VISION-LOSS".to_string(), UrgencyBand::SameDay),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{RequestFacts, evaluate};
    use crate::floor::{RedFlagSet, clinical_floor};
    use std::collections::HashSet;

    fn red_flag_set(pack: &StarterPack) -> RedFlagSet {
        pack.red_flags
            .iter()
            .fold(RedFlagSet::new(), |s, (code, band)| s.with(code, *band))
    }

    #[test]
    fn pack_is_non_empty_and_codes_are_unique() {
        let pack = starter_pack();
        assert!(!pack.rules.is_empty());
        assert!(!pack.red_flags.is_empty());

        let rule_codes: HashSet<_> = pack.rules.iter().map(|r| &r.code).collect();
        assert_eq!(rule_codes.len(), pack.rules.len(), "duplicate rule code");
        let flag_codes: HashSet<_> = pack.red_flags.iter().map(|(c, _)| c).collect();
        assert_eq!(
            flag_codes.len(),
            pack.red_flags.len(),
            "duplicate red-flag code"
        );
    }

    #[test]
    fn every_effect_is_non_lowering() {
        // Belt-and-braces over the type-system guarantee: the pack never tries to escalate *down*.
        for r in starter_pack().rules {
            for e in &r.then {
                if let Effect::EscalateTo(b) = e {
                    assert!(
                        *b > UrgencyBand::Routine,
                        "rule {} escalates to the floor or below",
                        r.code
                    );
                }
            }
        }
    }

    #[test]
    fn disengaged_high_need_patient_is_surfaced() {
        let pack = starter_pack();
        let mut facts = RequestFacts {
            age_years: 58,
            deprivation_decile: Some(10),
            ..Default::default()
        };
        facts.open_care_gaps.insert("CVD-RISK".to_string());
        facts.days_since_last_contact = Some(500);

        let floor = clinical_floor(&red_flag_set(&pack), &facts);
        let out = evaluate(&pack.rules, &facts, floor);
        // DEPRIVATION(15) + SURFACE-DISENGAGED(40) + OPEN-CARE-GAP(10) = 65, flagged for outreach.
        assert_eq!(out.priority_score, 65);
        assert!(out.flagged_for_outreach);
        assert_eq!(out.band, UrgencyBand::Routine); // lifted within band, not escalated
    }

    #[test]
    fn chest_pain_floor_cannot_be_lowered() {
        let pack = starter_pack();
        let facts = RequestFacts {
            presenting_codes: ["CHEST-PAIN".to_string()].into_iter().collect(),
            ..Default::default()
        };
        let floor = clinical_floor(&red_flag_set(&pack), &facts);
        let out = evaluate(&pack.rules, &facts, floor);
        assert_eq!(out.band, UrgencyBand::Emergency);
    }
}

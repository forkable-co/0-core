//! The proactive-care rules engine (target-model capability 7). Pure: given the **rules** (reference
//! data) and a patient's **facts** (derived from the longitudinal record), it computes what the patient
//! is **due** for — recalls, screening, care gaps. No I/O; exhaustively testable. This is the shift
//! from Evo's reactive, visit-centric recalls to continuous, rules-driven care.

use std::collections::{HashMap, HashSet};
use time::Date;

/// What makes a rule apply to a patient.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// The patient has this condition code on their problem list.
    HasCondition(String),
    /// The patient is at least this age.
    AgeAtLeast(u32),
}

impl Trigger {
    /// Build from the stored `(kind, value)` representation.
    pub fn from_db(kind: &str, value: &str) -> Option<Self> {
        match kind {
            "condition" => Some(Trigger::HasCondition(value.to_string())),
            "age" => value.parse().ok().map(Trigger::AgeAtLeast),
            _ => None,
        }
    }
}

/// A recall/screening rule (reference data — seeded/configured, not code).
#[derive(Clone, Debug)]
pub struct Rule {
    pub code: String,
    pub description: String,
    pub trigger: Trigger,
    /// The measurement/observation code that must be repeated periodically.
    pub measurement_code: String,
    pub interval_days: i64,
}

/// A patient's facts, derived from the record (assembled by the caller from clinical + patient data).
#[derive(Clone, Debug, Default)]
pub struct PatientFacts {
    pub age_years: u32,
    pub condition_codes: HashSet<String>,
    /// Most-recent date seen for each measurement/observation code.
    pub last_measurement: HashMap<String, Date>,
}

/// Something the patient is due for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueRecall {
    pub rule_code: String,
    pub description: String,
    pub due_date: Date,
    pub reason: String,
}

fn triggered(trigger: &Trigger, facts: &PatientFacts) -> bool {
    match trigger {
        Trigger::HasCondition(code) => facts.condition_codes.contains(code),
        Trigger::AgeAtLeast(age) => facts.age_years >= *age,
    }
}

/// Evaluate all rules against a patient's facts as of `today`, returning what's due. A rule fires when
/// it applies and its measurement is missing or older than the interval.
pub fn evaluate(rules: &[Rule], facts: &PatientFacts, today: Date) -> Vec<DueRecall> {
    let mut out = Vec::new();
    for rule in rules {
        if !triggered(&rule.trigger, facts) {
            continue;
        }
        let last = facts.last_measurement.get(&rule.measurement_code).copied();
        let (due, due_date, reason) = match last {
            None => (
                true,
                today,
                format!("{} never recorded", rule.measurement_code),
            ),
            Some(d) => {
                let overdue = (today - d).whole_days() > rule.interval_days;
                let next = d.saturating_add(time::Duration::days(rule.interval_days));
                (
                    overdue,
                    next,
                    format!("last {} on {}", rule.measurement_code, d),
                )
            }
        };
        if due {
            out.push(DueRecall {
                rule_code: rule.code.clone(),
                description: rule.description.clone(),
                due_date,
                reason,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn dm_rule() -> Rule {
        Rule {
            code: "DM-HBA1C".into(),
            description: "Diabetic HbA1c due (3-monthly)".into(),
            trigger: Trigger::HasCondition("73211009".into()), // diabetes
            measurement_code: "HBA1C".into(),
            interval_days: 90,
        }
    }

    fn facts(age: u32, conditions: &[&str], hba1c: Option<Date>) -> PatientFacts {
        let mut last = HashMap::new();
        if let Some(d) = hba1c {
            last.insert("HBA1C".to_string(), d);
        }
        PatientFacts {
            age_years: age,
            condition_codes: conditions.iter().map(|s| s.to_string()).collect(),
            last_measurement: last,
        }
    }

    #[test]
    fn diabetic_with_no_hba1c_is_due() {
        let out = evaluate(
            &[dm_rule()],
            &facts(60, &["73211009"], None),
            date!(2026 - 04 - 01),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule_code, "DM-HBA1C");
    }

    #[test]
    fn diabetic_with_recent_hba1c_is_not_due() {
        let out = evaluate(
            &[dm_rule()],
            &facts(60, &["73211009"], Some(date!(2026 - 03 - 20))),
            date!(2026 - 04 - 01),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn diabetic_with_stale_hba1c_is_due() {
        let out = evaluate(
            &[dm_rule()],
            &facts(60, &["73211009"], Some(date!(2025 - 01 - 01))),
            date!(2026 - 04 - 01),
        );
        assert_eq!(out.len(), 1);
        assert!(out[0].reason.contains("2025-01-01"));
    }

    #[test]
    fn non_diabetic_does_not_trigger() {
        let out = evaluate(
            &[dm_rule()],
            &facts(60, &["38341003"], None),
            date!(2026 - 04 - 01),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn age_trigger() {
        let rule = Rule {
            code: "CVD-RISK".into(),
            description: "CVD risk assessment due".into(),
            trigger: Trigger::AgeAtLeast(45),
            measurement_code: "CVDRISK".into(),
            interval_days: 1825,
        };
        let rules = [rule];
        assert_eq!(
            evaluate(&rules, &facts(50, &[], None), date!(2026 - 04 - 01)).len(),
            1
        );
        assert!(evaluate(&rules, &facts(30, &[], None), date!(2026 - 04 - 01)).is_empty());
    }
}

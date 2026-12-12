//! Versioned supplied reporting specification. Missing is never encoded as no/zero.
use crate::Result;
use crate::{Case, date, invalid, text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

/// A single filled reporting row: the values recorded against one report, versioned for optimistic
/// concurrency. Pure data — the persistence adapter stores it as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRow {
    pub id: Uuid,
    pub report: String,
    pub version: i64,
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub version: String,
    pub domains: Vec<String>,
    pub questions: Vec<Question>,
    pub reports: Vec<Report>,
    pub reference: BTreeMap<String, Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub id: u8,
    pub domain: u8,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub name: String,
    pub fields: Vec<Field>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub description: String,
    pub instructions: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub options: Vec<String>,
    pub guide_values: String,
    pub mapping_status: String,
}
pub fn catalog() -> Result<Catalog> {
    serde_json::from_str(include_str!("../data/catalog.json"))
        .map_err(|_| invalid("report specification unavailable"))
}
pub fn workforce(report: &str) -> bool {
    report.starts_with("Nav ")
}
pub fn decimal_cents(value: &str) -> Option<i64> {
    let (whole, part) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || part.len() > 2
        || !part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let cents = whole.parse::<i64>().ok()?.checked_mul(100)?;
    let fraction = if part.is_empty() {
        0
    } else {
        part.parse::<i64>().ok()? * if part.len() == 1 { 10 } else { 1 }
    };
    cents
        .checked_add(fraction)
        .filter(|v| *v > 0 && *v <= crate::MAX_MONEY)
}
pub fn check_shape(report: &str, values: &BTreeMap<String, String>) -> Result<()> {
    let c = catalog()?;
    let spec = c
        .reports
        .iter()
        .find(|r| r.name == report)
        .ok_or_else(|| invalid("unknown report sheet"))?;
    for (k, v) in values {
        if ![
            "_provider",
            "_period_start",
            "_period_end",
            "_case_id",
            "_patient_id",
            "_funding_id",
            "_payment_index",
            "_baseline_id",
            "_current_id",
            "_aim_id",
            "_exit_id",
        ]
        .contains(&k.as_str())
            && !spec.fields.iter().any(|f| f.name == *k)
        {
            return Err(invalid(format!("unknown reporting field {k}")));
        }
        if v.len() > 16000 || v.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(invalid("invalid or oversized reporting value"));
        }
    }
    text(
        values.get("_provider").map(String::as_str).unwrap_or(""),
        "report provider",
        200,
    )?;
    let start = values
        .get("_period_start")
        .ok_or_else(|| invalid("report period start required"))?;
    let end = values
        .get("_period_end")
        .ok_or_else(|| invalid("report period end required"))?;
    date(start)?;
    date(end)?;
    if start > end {
        return Err(invalid("report period is reversed"));
    }
    Ok(())
}
fn optional(name: &str, values: &BTreeMap<String, String>) -> bool {
    match name {
        "nav_end_date"
        | "svc_end_date"
        | "offboard_date"
        | "offbrd_score"
        | "address_line_2"
        | "progression_comment" => true,
        "status_reason_exited" => values.get("active_status").is_none_or(|s| s != "exited"),
        "status_reason_non-enrolled" => values
            .get("active_status")
            .is_none_or(|s| s != "nonenrolled"),
        _ => false,
    }
}
pub fn validate(rows: &[ReportRow]) -> Result<Vec<String>> {
    let c = catalog()?;
    let mut issues = vec![];
    let mut unique = HashSet::new();
    if rows.is_empty() {
        issues.push("No reporting rows for this provider and period".into());
    }
    for row in rows {
        let prefix = format!("{} / {}", row.report, row.id);
        let Some(spec) = c.reports.iter().find(|r| r.name == row.report) else {
            issues.push(format!("{prefix}: unknown report"));
            continue;
        };
        if let Err(e) = check_shape(&row.report, &row.values) {
            issues.push(format!("{prefix}: {e}"));
        }
        for f in &spec.fields {
            let v = row.values.get(&f.name).map(|s| s.trim()).unwrap_or("");
            if !v.is_empty() && f.mapping_status != "matched" {
                issues.push(format!("{prefix}: {} has an unresolved source definition or output code; confirm the funder's specification before final export",f.name));
            }
            if v.is_empty() {
                if !optional(&f.name, &row.values) {
                    issues.push(format!("{prefix}: {} is missing", f.name));
                }
                continue;
            }
            if !f.options.is_empty() && !f.options.iter().any(|s| s == v) {
                issues.push(format!(
                    "{prefix}: {} must use a supplied reference value",
                    f.name
                ));
            }
            if f.kind.to_lowercase().contains("date") && date(v).is_err() {
                issues.push(format!("{prefix}: {} must be YYYY-MM-DD", f.name));
            }
            if f.name.ends_with("_score") && !["1", "2", "3", "4"].contains(&v) {
                issues.push(format!(
                    "{prefix}: {} must be 1–4; not-a-focus 0 cannot be reported as a score",
                    f.name
                ));
            }
            if f.name == "amount" && decimal_cents(v).is_none() {
                issues.push(format!(
                    "{prefix}: amount must be positive actual NZD expenditure"
                ));
            }
            if (f.name == "amount" || f.name == "nav_FTE") && v.parse::<f64>().is_err() {
                issues.push(format!("{prefix}: {} must be numeric", f.name));
            }
            if f.name == "nav_FTE"
                && v.parse::<f64>()
                    .is_ok_and(|n| !n.is_finite() || !(0.0..=1.0).contains(&n))
            {
                issues.push(format!("{prefix}: monthly FTE must be 0–1"));
            }
            if f.kind.to_lowercase() == "integer" && v.parse::<i64>().is_err() {
                issues.push(format!("{prefix}: {} must be an integer", f.name));
            }
        }
        if row.report == "Progression Report" {
            let key = format!(
                "{:?}",
                [
                    "client_id",
                    "whanau_id",
                    "indicator",
                    "_period_start",
                    "_period_end"
                ]
                .map(|k| row.values.get(k))
            );
            if !unique.insert(key) {
                issues.push(format!(
                    "{prefix}: duplicate member/indicator in the reporting period"
                ));
            }
            if row
                .values
                .get("offboard_date")
                .is_some_and(|v| !v.is_empty())
                && row.values.get("offbrd_score").is_none_or(|v| v.is_empty())
            {
                issues.push(format!("{prefix}: exit date requires exit score"));
            }
        }
        if row.report == "Progression Comment Report"
            && row.values.get("ds_provider") != row.values.get("_provider")
        {
            issues.push(format!(
                "{prefix}: transfer provider must match the selected reporting provider"
            ));
        }
        for key in ["nav_end_date", "offboard_date", "svc_end_date"] {
            if row
                .values
                .get(key)
                .is_some_and(|v| !v.is_empty() && *v > crate::today())
            {
                issues.push(format!(
                    "{prefix}: {key} cannot be a future actual exit date"
                ));
            }
        }
    }
    Ok(issues)
}

/// The patient-register facts a case-derived report row may carry. Supplied by the caller from the
/// consented clinical record; the crate never reaches the register itself.
pub struct PatientFacts {
    pub given: String,
    pub surname: String,
    pub dob: String,
    pub address_line_1: Option<String>,
    pub address_line_2: Option<String>,
    pub suburb: Option<String>,
    pub city: Option<String>,
    pub postal_code: Option<String>,
}

/// Month abbreviation ("jan".."dec") for a recorded payment/assessment date.
pub fn payment_month(value: &str) -> Result<String> {
    let d = date(value)?;
    Ok([
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ][d.month() as usize - 1]
        .into())
}

/// A case-derived progression score must be a confirmed 1–4. A missing or not-a-focus (0) score is
/// never coerced and no row is created, so the creation rule here matches validate()'s requirement
/// that these fields be present and in range.
pub fn required_progression_score(field: &str, score: Option<u8>) -> Result<String> {
    match score {
        Some(s @ 1..=4) => Ok(s.to_string()),
        _ => Err(invalid(format!(
            "{field} requires a confirmed source score of 1–4; missing/not-a-focus scores cannot be reported. No row created; retain the assessment and await funder guidance."
        ))),
    }
}

/// Derive a case-linked report row's values from the confirmed case record. Scores, periods and
/// recorded payments come only from the aggregate — never fabricated. Kept beside `validate` so the
/// creation and validation halves of the reporting invariant cannot drift apart.
pub fn build_case_row(
    case: &Case,
    patient_id: Uuid,
    report: &str,
    facts: &PatientFacts,
    mut values: BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    if ![
        "Individual Report",
        "Progression Report",
        "Referral Report",
        "OWI-WPS Report",
        "Areas of Need Report",
        "Progression Comment Report",
    ]
    .contains(&report)
    {
        return Err(invalid("this report is not case-derived"));
    }
    let spec = catalog()?
        .reports
        .into_iter()
        .find(|r| r.name == report)
        .ok_or_else(|| invalid("unknown report"))?;
    for (key, value) in [
        ("client_id", patient_id.to_string()),
        ("client_name", facts.given.clone()),
        ("client_surname", facts.surname.clone()),
        ("client_dob", facts.dob.clone()),
        ("whanau_id", case.id.to_string()),
    ] {
        if spec.fields.iter().any(|f| f.name == key) {
            values.insert(key.into(), value);
        }
    }
    if report == "Individual Report" {
        for (key, value) in [
            ("address_line_1", facts.address_line_1.clone()),
            ("address_line_2", facts.address_line_2.clone()),
            ("suburb", facts.suburb.clone()),
            ("city", facts.city.clone()),
            ("postal_code", facts.postal_code.clone()),
        ] {
            if let Some(value) = value {
                values.insert(key.into(), value);
            }
        }
    }
    values.insert("_case_id".into(), case.id.to_string());
    values.insert("_patient_id".into(), patient_id.to_string());
    if report == "Progression Report" {
        let period_end = values
            .get("_period_end")
            .cloned()
            .ok_or_else(|| invalid("reporting period required"))?;
        let base = case
            .assessments
            .iter()
            .find(|s| s.kind == "baseline")
            .ok_or_else(|| invalid("record a baseline assessment first"))?;
        let current = case
            .assessments
            .iter()
            .filter(|s| s.kind != "aim" && s.date <= period_end)
            .max_by_key(|s| &s.date)
            .ok_or_else(|| invalid("assessment required"))?;
        let aim = case
            .assessments
            .iter()
            .filter(|s| s.kind == "aim" && s.date <= period_end)
            .max_by_key(|s| &s.date)
            .ok_or_else(|| invalid("five-year aims required"))?;
        // One deliberately selected indicator per draft: avoids partial multi-row saves.
        let i = values
            .get("indicator")
            .and_then(|s| s.strip_prefix("indicator"))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|i| (1..=14).contains(i))
            .ok_or_else(|| {
                invalid("choose an explicit indicator1–indicator14 for this reporting member")
            })?;
        let idx = i - 1;
        for (key, score) in [
            ("onbrd_score", base.scores[idx]),
            ("curr_score", current.scores[idx]),
            ("aim_score", aim.scores[idx]),
        ] {
            values.insert(key.into(), required_progression_score(key, score)?);
        }
        values.insert("onboard_date".into(), base.date.clone());
        values.insert("_baseline_id".into(), base.id.to_string());
        values.insert("_current_id".into(), current.id.to_string());
        values.insert("_aim_id".into(), aim.id.to_string());
        values.insert("assess_date".into(), current.date.clone());
        values.insert("progression_comment".into(), current.narrative.clone());
        if let Some(exit) = case
            .assessments
            .iter()
            .filter(|s| s.kind == "exit" && s.date <= period_end)
            .max_by_key(|s| &s.date)
        {
            values.insert("offboard_date".into(), exit.date.clone());
            values.insert("_exit_id".into(), exit.id.to_string());
            values.insert(
                "offbrd_score".into(),
                exit.scores[idx]
                    .filter(|s| *s > 0)
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
            );
        }
    }
    // OWI expenditure cannot be fabricated from approvals. A reviewed actual payment is required.
    if report == "OWI-WPS Report" {
        let fid = values
            .get("_funding_id")
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| invalid("choose one actual recorded funding payment"))?;
        let idx = values
            .get("_payment_index")
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| invalid("choose one actual recorded funding payment"))?;
        let funding = case
            .funding
            .iter()
            .find(|f| f.id == fid)
            .ok_or_else(|| invalid("funding source not found"))?;
        let payment = funding
            .payments
            .get(idx)
            .ok_or_else(|| invalid("actual payment not found"))?;
        values.insert(
            "amount".into(),
            format!(
                "{}.{:02}",
                payment.amount_cents / 100,
                payment.amount_cents % 100
            ),
        );
        values.insert("month".into(), payment_month(&payment.date)?);
        values
            .entry("owi_description".into())
            .or_insert_with(|| funding.purpose.clone());
    }
    Ok(values)
}

/// Verify a report row's claimed provenance against the confirmed case: the reporting member, the
/// selected recorded payment, and every assessment-derived score/date. Pure domain checks over the
/// aggregate; access authorisation is the caller's responsibility.
pub fn verify_links(case: &Case, values: &BTreeMap<String, String>) -> Result<()> {
    let member = values
        .get("_patient_id")
        .and_then(|p| Uuid::parse_str(p).ok())
        .ok_or_else(|| invalid("explicit reporting member required"))?;
    if !case.members.iter().any(|m| m.patient_id == member) {
        return Err(invalid("report member does not belong to source case"));
    }
    if let Some(fid) = values.get("_funding_id") {
        let fid = Uuid::parse_str(fid).map_err(|_| invalid("invalid funding source"))?;
        let idx = values
            .get("_payment_index")
            .and_then(|i| i.parse::<usize>().ok())
            .ok_or_else(|| invalid("recorded payment selection required"))?;
        let payment = case
            .funding
            .iter()
            .find(|f| f.id == fid)
            .and_then(|f| f.payments.get(idx))
            .ok_or_else(|| invalid("recorded payment unavailable"))?;
        let expected = format!(
            "{}.{:02}",
            payment.amount_cents / 100,
            payment.amount_cents % 100
        );
        if values.get("amount") != Some(&expected)
            || values.get("month") != Some(&payment_month(&payment.date)?)
        {
            return Err(invalid(
                "reported expenditure must match the selected actual payment amount and month",
            ));
        }
        let start = values
            .get("_period_start")
            .ok_or_else(|| invalid("reporting period required"))?;
        let end = values
            .get("_period_end")
            .ok_or_else(|| invalid("reporting period required"))?;
        if &payment.date < start || &payment.date > end {
            return Err(invalid(
                "the actual payment date lies outside this reporting period",
            ));
        }
    }
    for (meta, field, kind) in [
        ("_baseline_id", "onbrd_score", "baseline"),
        ("_current_id", "curr_score", ""),
        ("_aim_id", "aim_score", "aim"),
        ("_exit_id", "offbrd_score", "exit"),
    ] {
        if let Some(aid) = values.get(meta) {
            let i = values
                .get("indicator")
                .and_then(|s| s.strip_prefix("indicator"))
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|i| (1..=14).contains(i))
                .ok_or_else(|| invalid("valid reporting indicator required"))?;
            let assessment = case
                .assessments
                .iter()
                .find(|s| {
                    s.id.to_string() == *aid
                        && (if kind.is_empty() {
                            s.kind != "aim"
                        } else {
                            s.kind == kind
                        })
                })
                .ok_or_else(|| invalid("source assessment unavailable"))?;
            let score = assessment.scores[i - 1]
                .filter(|s| *s > 0)
                .map(|s| s.to_string())
                .unwrap_or_default();
            if values.get(field).map(String::as_str).unwrap_or("") != score {
                return Err(invalid(
                    "report score differs from the confirmed source assessment",
                ));
            }
            let date_field = match field {
                "onbrd_score" => "onboard_date",
                "curr_score" => "assess_date",
                "aim_score" => "aim_date",
                _ => "offboard_date",
            };
            if values
                .get(date_field)
                .is_some_and(|date| date != &assessment.date)
                || values
                    .get("_period_end")
                    .is_some_and(|end| assessment.date > *end)
            {
                return Err(invalid(
                    "report date differs from the source assessment or lies after the reporting period",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progression_requires_each_confirmed_reporting_score_without_coercion() {
        for field in ["onbrd_score", "curr_score", "aim_score"] {
            for score in [None, Some(0), Some(5)] {
                assert!(required_progression_score(field, score).is_err());
            }
            for score in 1..=4 {
                assert_eq!(
                    required_progression_score(field, Some(score)).unwrap(),
                    score.to_string()
                );
            }
        }
    }
}

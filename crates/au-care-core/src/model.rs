//! Domain types, validation, and real-time AUD budget calculations for Australian care delivery
//! (NDIS, Support at Home, and CHSP). Strictly separate from NZ NHI, NZ subsidy, and NZ GST.
use crate::{Error, Result};
use identifiers::Ihi;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use time::{Date, OffsetDateTime, macros::format_description};
use uuid::Uuid;

pub fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub subject: String,
    pub permissions: HashSet<String>,
}

impl Actor {
    pub fn require(&self, scope: &str) -> Result<()> {
        if self.permissions.contains(scope) {
            Ok(())
        } else {
            Err(Error::Forbidden(format!("missing scope {scope}")))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
    Ndis,
    SupportAtHome,
    Chsp,
}

impl Program {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ndis => "ndis",
            Self::SupportAtHome => "support_at_home",
            Self::Chsp => "chsp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ndis => "NDIS",
            Self::SupportAtHome => "Support at Home",
            Self::Chsp => "CHSP",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "ndis" => Ok(Self::Ndis),
            "support_at_home" => Ok(Self::SupportAtHome),
            "chsp" => Ok(Self::Chsp),
            _ => Err(invalid("program must be ndis, support_at_home, or chsp")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanManagement {
    AgencyManaged,
    PlanManaged,
    SelfManaged,
}

impl PlanManagement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgencyManaged => "agency_managed",
            Self::PlanManaged => "plan_managed",
            Self::SelfManaged => "self_managed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "agency_managed" => Ok(Self::AgencyManaged),
            "plan_managed" => Ok(Self::PlanManaged),
            "self_managed" => Ok(Self::SelfManaged),
            _ => Err(invalid(
                "plan_management must be agency_managed, plan_managed, or self_managed",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgreementStatus {
    Draft,
    Active,
    Expired,
    Ended,
}

impl AgreementStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
            Self::Expired => "expired",
            Self::Ended => "ended",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "draft" => Ok(Self::Draft),
            "active" => Ok(Self::Active),
            "expired" => Ok(Self::Expired),
            "ended" => Ok(Self::Ended),
            _ => Err(invalid(
                "agreement status must be draft, active, expired, or ended",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Draft,
    Active,
    Completed,
    Cancelled,
}

impl PlanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "draft" => Ok(Self::Draft),
            "active" => Ok(Self::Active),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(invalid(
                "plan status must be draft, active, completed, or cancelled",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Active,
    Achieved,
    Paused,
}

impl GoalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Achieved => "achieved",
            Self::Paused => "paused",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "active" => Ok(Self::Active),
            "achieved" => Ok(Self::Achieved),
            "paused" => Ok(Self::Paused),
            _ => Err(invalid("goal status must be active, achieved, or paused")),
        }
    }
}

pub const AU_STATES: [&str; 8] = ["NSW", "VIC", "QLD", "WA", "SA", "TAS", "ACT", "NT"];

pub fn parse_date(value: &str, field: &str) -> Result<Date> {
    let fmt = format_description!("[year]-[month]-[day]");
    Date::parse(value.trim(), &fmt)
        .map_err(|_| invalid(format!("{field} must be a valid YYYY-MM-DD date")))
}

pub fn format_date(d: Date) -> String {
    let fmt = format_description!("[year]-[month]-[day]");
    d.format(&fmt).unwrap_or_default()
}

pub fn clean_required(value: &str, field: &str, max_len: usize) -> Result<String> {
    let s = value.trim();
    if s.is_empty() {
        return Err(invalid(format!("{field} is required")));
    }
    if s.chars().count() > max_len {
        return Err(invalid(format!(
            "{field} must be at most {max_len} characters"
        )));
    }
    Ok(s.to_owned())
}

pub fn clean_optional(value: Option<&str>, field: &str, max_len: usize) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => {
            if s.chars().count() > max_len {
                return Err(invalid(format!(
                    "{field} must be at most {max_len} characters"
                )));
            }
            Ok(Some(s.to_owned()))
        }
    }
}

/// Validate Australian IHI using the shared HL7 AU Base syntax + Luhn checksum validator.
/// Syntax validation only — never implies HI Service verification.
pub fn validate_optional_ihi(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => {
            let parsed = Ihi::parse(raw).map_err(invalid)?;
            Ok(Some(parsed.as_str().to_owned()))
        }
    }
}

/// Validate NDIS participant number syntax (9 ASCII digits, unverified locally).
pub fn validate_optional_ndis_number(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => {
            let compact: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if compact.len() != 9 || !compact.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid(
                    "NDIS participant number must contain exactly 9 ASCII digits",
                ));
            }
            Ok(Some(compact))
        }
    }
}

/// Validate My Aged Care / Services Australia client ID syntax (unverified locally).
/// Accepts `AC` followed by 8 digits (e.g. `AC12345678`) or 8-12 uppercase ASCII alphanumeric chars.
pub fn validate_optional_aged_care_id(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => {
            let upper = raw.to_ascii_uppercase();
            if !(8..=12).contains(&upper.len()) || !upper.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                return Err(invalid(
                    "Aged Care client ID must be 8 to 12 ASCII alphanumeric characters (e.g. AC12345678)",
                ));
            }
            Ok(Some(upper))
        }
    }
}

pub fn validate_optional_au_state(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => {
            let upper = raw.to_ascii_uppercase();
            if !AU_STATES.contains(&upper.as_str()) {
                return Err(invalid(
                    "state must be an Australian state/territory (NSW, VIC, QLD, WA, SA, TAS, ACT, NT)",
                ));
            }
            Ok(Some(upper))
        }
    }
}

pub fn validate_optional_au_postcode(value: Option<&str>) -> Result<Option<String>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => {
            if raw.len() != 4 || !raw.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("Australian postcode must be exactly 4 digits"));
            }
            Ok(Some(raw.to_owned()))
        }
    }
}

pub fn validate_programs(programs: &[Program]) -> Result<Vec<Program>> {
    if programs.is_empty() {
        return Err(invalid(
            "select at least one Australian care program (NDIS, Support at Home, or CHSP)",
        ));
    }
    let mut seen = Vec::new();
    for p in programs {
        if !seen.contains(p) {
            seen.push(*p);
        }
    }
    Ok(seen)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetSummary {
    pub currency: String,
    pub allocated_cents: i64,
    pub rollover_cents: i64,
    pub total_available_cents: i64,
    pub committed_cents: i64,
    pub delivered_cents: i64,
    pub remaining_cents: i64,
    pub utilisation_pct: u8,
}

impl BudgetSummary {
    pub fn from_lines(lines: &[BudgetLine], plan_rollover_cents: i64) -> Self {
        let mut allocated: i64 = 0;
        let mut line_rollover: i64 = 0;
        let mut committed: i64 = 0;
        let mut delivered: i64 = 0;
        for l in lines {
            allocated = allocated.saturating_add(l.allocated_cents);
            line_rollover = line_rollover.saturating_add(l.rollover_cents);
            committed = committed.saturating_add(l.committed_cents);
            delivered = delivered.saturating_add(l.delivered_cents);
        }
        let rollover = plan_rollover_cents.saturating_add(line_rollover);
        let total_available = allocated.saturating_add(rollover);
        let used = committed.saturating_add(delivered);
        let remaining = total_available.saturating_sub(used);
        let utilisation_pct = if total_available <= 0 {
            0
        } else {
            let pct = (used.saturating_mul(100)) / total_available;
            u8::try_from(pct.clamp(0, 100)).unwrap_or(100)
        };
        Self {
            currency: "AUD".into(),
            allocated_cents: allocated,
            rollover_cents: rollover,
            total_available_cents: total_available,
            committed_cents: committed,
            delivered_cents: delivered,
            remaining_cents: remaining,
            utilisation_pct,
        }
    }

    pub fn combine(summaries: &[BudgetSummary]) -> Self {
        let mut allocated: i64 = 0;
        let mut rollover: i64 = 0;
        let mut committed: i64 = 0;
        let mut delivered: i64 = 0;
        for s in summaries {
            allocated = allocated.saturating_add(s.allocated_cents);
            rollover = rollover.saturating_add(s.rollover_cents);
            committed = committed.saturating_add(s.committed_cents);
            delivered = delivered.saturating_add(s.delivered_cents);
        }
        let total_available = allocated.saturating_add(rollover);
        let used = committed.saturating_add(delivered);
        let remaining = total_available.saturating_sub(used);
        let utilisation_pct = if total_available <= 0 {
            0
        } else {
            let pct = (used.saturating_mul(100)) / total_available;
            u8::try_from(pct.clamp(0, 100)).unwrap_or(100)
        };
        Self {
            currency: "AUD".into(),
            allocated_cents: allocated,
            rollover_cents: rollover,
            total_available_cents: total_available,
            committed_cents: committed,
            delivered_cents: delivered,
            remaining_cents: remaining,
            utilisation_pct,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuClient {
    pub id: Uuid,
    pub country: String,
    pub given_name: String,
    pub family_name: String,
    pub preferred_name: Option<String>,
    pub date_of_birth: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub suburb: Option<String>,
    pub state: Option<String>,
    pub postcode: Option<String>,
    pub ihi: Option<String>,
    pub ndis_number: Option<String>,
    pub aged_care_id: Option<String>,
    pub registry_verified: bool,
    pub programs: Vec<Program>,
    pub active: bool,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuClientListItem {
    pub client: AuClient,
    pub active_plans: usize,
    pub active_agreements: usize,
    pub budget: BudgetSummary,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServiceAgreement {
    pub id: Uuid,
    pub client_id: Uuid,
    pub program: Program,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub status: AgreementStatus,
    pub signed_by: Option<String>,
    pub signed_at: Option<String>,
    pub terms_summary: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanGoal {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub description: String,
    pub category: String,
    pub status: GoalStatus,
    pub target_date: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BudgetLine {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub category: String,
    pub allocated_cents: i64,
    pub rollover_cents: i64,
    pub committed_cents: i64,
    pub delivered_cents: i64,
    pub remaining_cents: i64,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CarePlan {
    pub id: Uuid,
    pub client_id: Uuid,
    pub program: Program,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub status: PlanStatus,
    pub plan_management: Option<PlanManagement>,
    pub quarter_label: Option<String>,
    pub rollover_cents: i64,
    pub goals: Vec<PlanGoal>,
    pub budgets: Vec<BudgetLine>,
    pub summary: BudgetSummary,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuAuditEvent {
    pub seq: i64,
    pub id: Uuid,
    pub client_id: Option<Uuid>,
    pub actor_subject: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<Uuid>,
    pub summary: String,
    pub entry_hash: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuClientDetail {
    pub client: AuClient,
    pub agreements: Vec<ServiceAgreement>,
    pub plans: Vec<CarePlan>,
    pub budget: BudgetSummary,
    pub audit: Vec<AuAuditEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DraftAction {
    pub kind: String,
    pub title: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClientSummaryDraft {
    pub client_id: Uuid,
    pub summary: String,
    pub attention_items: Vec<String>,
    pub suggested_actions: Vec<DraftAction>,
    pub disclaimer: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAuClient {
    pub given_name: String,
    pub family_name: String,
    pub preferred_name: Option<String>,
    pub date_of_birth: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub suburb: Option<String>,
    pub state: Option<String>,
    pub postcode: Option<String>,
    pub ihi: Option<String>,
    pub ndis_number: Option<String>,
    pub aged_care_id: Option<String>,
    pub programs: Vec<Program>,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAgreement {
    pub program: Program,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub status: Option<AgreementStatus>,
    pub signed_by: Option<String>,
    pub terms_summary: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgreementStatusInput {
    pub status: AgreementStatus,
    pub signed_by: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewBudgetLine {
    pub category: String,
    pub allocated_cents: i64,
    #[serde(default)]
    pub rollover_cents: i64,
    #[serde(default)]
    pub committed_cents: i64,
    #[serde(default)]
    pub delivered_cents: i64,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGoal {
    pub description: String,
    pub category: String,
    pub target_date: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalStatusInput {
    pub status: GoalStatus,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCarePlan {
    pub program: Program,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub status: Option<PlanStatus>,
    pub plan_management: Option<PlanManagement>,
    pub quarter_label: Option<String>,
    #[serde(default)]
    pub rollover_cents: i64,
    #[serde(default)]
    pub goals: Vec<NewGoal>,
    #[serde(default)]
    pub budgets: Vec<NewBudgetLine>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetUsageInput {
    #[serde(default)]
    pub committed_delta_cents: i64,
    #[serde(default)]
    pub delivered_delta_cents: i64,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct AuditRecord<'a> {
    pub tenant_id: Uuid,
    pub client_id: Option<Uuid>,
    pub actor_subject: &'a str,
    pub action: &'a str,
    pub resource_type: &'a str,
    pub resource_id: Option<Uuid>,
    pub summary: &'a str,
}

/// Deterministic SHA-256 hash chain entry for tamper-evident audit logging.
pub fn compute_audit_hash(prev_hash: &str, rec: &AuditRecord<'_>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(rec.tenant_id.as_bytes());
    hasher.update(b"|");
    if let Some(cid) = rec.client_id {
        hasher.update(cid.as_bytes());
    }
    hasher.update(b"|");
    hasher.update(rec.actor_subject.as_bytes());
    hasher.update(b"|");
    hasher.update(rec.action.as_bytes());
    hasher.update(b"|");
    hasher.update(rec.resource_type.as_bytes());
    hasher.update(b"|");
    if let Some(rid) = rec.resource_id {
        hasher.update(rid.as_bytes());
    }
    hasher.update(b"|");
    hasher.update(rec.summary.as_bytes());
    hex::encode(hasher.finalize())
}

/// Deterministic plain-English client summary and human-confirmed draft actions.
/// Never invents clinical/funding facts and never auto-executes mutations.
pub fn build_summary_draft(detail: &AuClientDetail, today: Date) -> ClientSummaryDraft {
    let c = &detail.client;
    let display_name = c
        .preferred_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|p| format!("{p} ({} {})", c.given_name, c.family_name))
        .unwrap_or_else(|| format!("{} {}", c.given_name, c.family_name));
    let prog_labels: Vec<&str> = c.programs.iter().map(|p| p.label()).collect();
    let active_plans = detail
        .plans
        .iter()
        .filter(|p| p.status == PlanStatus::Active)
        .count();
    let active_agreements = detail
        .agreements
        .iter()
        .filter(|a| a.status == AgreementStatus::Active)
        .count();

    let mut attention = Vec::new();
    let mut actions = Vec::new();

    if active_agreements == 0 {
        attention.push("No active service agreement recorded.".into());
        actions.push(DraftAction {
            kind: "create_agreement".into(),
            title: "Draft service agreement".into(),
            reason: "Client has no active service agreement covering enrolled programs.".into(),
        });
    }
    for ag in &detail.agreements {
        if ag.status == AgreementStatus::Active
            && let Ok(end) = parse_date(&ag.end_date, "end_date")
        {
            let days = (end - today).whole_days();
            if days < 0 {
                attention.push(format!(
                    "Service agreement '{}' expired on {}.",
                    ag.title, ag.end_date
                ));
                actions.push(DraftAction {
                    kind: "renew_agreement".into(),
                    title: format!("Renew '{}'", ag.title),
                    reason: "Agreement end date has passed.".into(),
                });
            } else if days <= 30 {
                attention.push(format!(
                    "Service agreement '{}' expires in {} days ({}).",
                    ag.title, days, ag.end_date
                ));
            }
        }
    }

    if active_plans == 0 {
        attention.push("No active care plan or budget period recorded.".into());
        actions.push(DraftAction {
            kind: "create_plan".into(),
            title: "Create active plan & budget".into(),
            reason: "Add an NDIS plan, Support at Home quarterly budget, or CHSP allocation."
                .into(),
        });
    }

    for plan in &detail.plans {
        if plan.status == PlanStatus::Active {
            if plan.summary.remaining_cents < 0 {
                attention.push(format!(
                    "Plan '{}' is over budget by AUD {:.2}.",
                    plan.title,
                    (-plan.summary.remaining_cents) as f64 / 100.0
                ));
            } else if plan.summary.utilisation_pct >= 85 {
                attention.push(format!(
                    "Plan '{}' is at {}% utilisation (AUD {:.2} remaining).",
                    plan.title,
                    plan.summary.utilisation_pct,
                    plan.summary.remaining_cents as f64 / 100.0
                ));
            }
            if let Ok(end) = parse_date(&plan.end_date, "end_date") {
                let days = (end - today).whole_days();
                if (0..=30).contains(&days) {
                    attention.push(format!(
                        "Plan '{}' review period ends in {} days ({}).",
                        plan.title, days, plan.end_date
                    ));
                    actions.push(DraftAction {
                        kind: "plan_review".into(),
                        title: format!("Prepare review for '{}'", plan.title),
                        reason: "Plan end date is within 30 days.".into(),
                    });
                }
            }
        }
    }

    if c.programs.contains(&Program::Ndis) && c.ndis_number.is_none() {
        attention.push("Enrolled in NDIS without a recorded NDIS participant number.".into());
    }
    if (c.programs.contains(&Program::SupportAtHome) || c.programs.contains(&Program::Chsp))
        && c.aged_care_id.is_none()
    {
        attention.push("Enrolled in Aged Care without a recorded Aged Care client ID.".into());
    }
    if c.ihi.is_some() || c.ndis_number.is_some() || c.aged_care_id.is_some() {
        attention.push(
            "Recorded AU identifiers are syntax-validated only (not HI Service / NDIS PACE / Services Australia verified)."
                .into(),
        );
    }

    let summary = format!(
        "{display_name} is enrolled in {} with {active_plans} active plan(s) and {active_agreements} active service agreement(s). Available AUD {:.2} (committed AUD {:.2}, delivered AUD {:.2}, remaining AUD {:.2}, {}% utilised).",
        prog_labels.join(", "),
        detail.budget.total_available_cents as f64 / 100.0,
        detail.budget.committed_cents as f64 / 100.0,
        detail.budget.delivered_cents as f64 / 100.0,
        detail.budget.remaining_cents as f64 / 100.0,
        detail.budget.utilisation_pct
    );

    ClientSummaryDraft {
        client_id: c.id,
        summary,
        attention_items: attention,
        suggested_actions: actions,
        disclaimer: "Draft summary only. Nothing is created, modified, or submitted until a staff member explicitly confirms.".into(),
    }
}

pub fn format_ts(ts: OffsetDateTime) -> String {
    ts.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_au_identifiers_and_postcodes() {
        assert!(validate_optional_ihi(Some("8003608833357361")).is_ok());
        assert!(validate_optional_ihi(Some("8003600000000000")).is_err());
        assert_eq!(
            validate_optional_ndis_number(Some("430 123 456")).expect("valid ndis"),
            Some("430123456".to_string())
        );
        assert!(validate_optional_ndis_number(Some("12345")).is_err());
        assert_eq!(
            validate_optional_aged_care_id(Some("ac12345678")).expect("valid ac id"),
            Some("AC12345678".to_string())
        );
        assert!(validate_optional_aged_care_id(Some("AC-12")).is_err());
        assert_eq!(
            validate_optional_au_state(Some("nsw")).expect("valid state"),
            Some("NSW".to_string())
        );
        assert!(validate_optional_au_state(Some("AKL")).is_err());
        assert_eq!(
            validate_optional_au_postcode(Some("2000")).expect("valid postcode"),
            Some("2000".to_string())
        );
        assert!(validate_optional_au_postcode(Some("200")).is_err());
    }

    #[test]
    fn budget_summary_tracks_rollover_and_utilisation_in_aud_cents() {
        let plan_id = Uuid::new_v4();
        let lines = vec![
            BudgetLine {
                id: Uuid::new_v4(),
                plan_id,
                category: "Core Supports".into(),
                allocated_cents: 1_000_000,
                rollover_cents: 100_000,
                committed_cents: 250_000,
                delivered_cents: 300_000,
                remaining_cents: 550_000,
                notes: None,
            },
            BudgetLine {
                id: Uuid::new_v4(),
                plan_id,
                category: "Capacity Building".into(),
                allocated_cents: 400_000,
                rollover_cents: 0,
                committed_cents: 100_000,
                delivered_cents: 150_000,
                remaining_cents: 150_000,
                notes: None,
            },
        ];
        let summary = BudgetSummary::from_lines(&lines, 50_000);
        assert_eq!(summary.currency, "AUD");
        assert_eq!(summary.allocated_cents, 1_400_000);
        assert_eq!(summary.rollover_cents, 150_000);
        assert_eq!(summary.total_available_cents, 1_550_000);
        assert_eq!(summary.committed_cents, 350_000);
        assert_eq!(summary.delivered_cents, 450_000);
        assert_eq!(summary.remaining_cents, 750_000);
        assert_eq!(summary.utilisation_pct, 51);
    }

    #[test]
    fn audit_hash_chain_changes_on_any_tamper() {
        let tenant = Uuid::new_v4();
        let client = Some(Uuid::new_v4());
        let r1 = AuditRecord {
            tenant_id: tenant,
            client_id: client,
            actor_subject: "staff-1",
            action: "client.registered",
            resource_type: "client",
            resource_id: client,
            summary: "Registered AU client",
        };
        let r2 = AuditRecord {
            summary: "Tampered summary",
            ..r1
        };
        let h1 = compute_audit_hash("genesis", &r1);
        let h2 = compute_audit_hash("genesis", &r2);
        assert_ne!(h1, h2);
        assert_eq!(h1.len(), 64);
    }
}

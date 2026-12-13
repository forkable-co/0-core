//! Pure domain models and compliance checks for Australian workforce onboarding, mandatory
//! credential expiry alerts, incident reportability triage (draft-only, human-confirmed),
//! and NDIS / Aged Care Quality Standards audit evidence.
use crate::Result;
use crate::model::{Program, invalid};
use serde::{Deserialize, Serialize};
use time::{Date, Duration};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingStage {
    Invited,
    Screening,
    Induction,
    Ready,
    Suspended,
}

impl OnboardingStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invited => "invited",
            Self::Screening => "screening",
            Self::Induction => "induction",
            Self::Ready => "ready",
            Self::Suspended => "suspended",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "invited" => Ok(Self::Invited),
            "screening" => Ok(Self::Screening),
            "induction" => Ok(Self::Induction),
            "ready" => Ok(Self::Ready),
            "suspended" => Ok(Self::Suspended),
            _ => Err(invalid(
                "onboarding_stage must be invited, screening, induction, ready, or suspended",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialKind {
    NdisWorkerScreening,
    PoliceCheck,
    FirstAidCpr,
    Wwcc,
    AhpraRegistration,
    DriversLicence,
    Other,
}

impl CredentialKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NdisWorkerScreening => "ndis_worker_screening",
            Self::PoliceCheck => "police_check",
            Self::FirstAidCpr => "first_aid_cpr",
            Self::Wwcc => "wwcc",
            Self::AhpraRegistration => "ahpra_registration",
            Self::DriversLicence => "drivers_licence",
            Self::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::NdisWorkerScreening => "NDIS Worker Screening Check",
            Self::PoliceCheck => "National Police Check",
            Self::FirstAidCpr => "First Aid / CPR",
            Self::Wwcc => "Working With Children Check",
            Self::AhpraRegistration => "AHPRA Registration",
            Self::DriversLicence => "Driver's Licence",
            Self::Other => "Other Credential",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "ndis_worker_screening" => Ok(Self::NdisWorkerScreening),
            "police_check" => Ok(Self::PoliceCheck),
            "first_aid_cpr" => Ok(Self::FirstAidCpr),
            "wwcc" => Ok(Self::Wwcc),
            "ahpra_registration" => Ok(Self::AhpraRegistration),
            "drivers_licence" => Ok(Self::DriversLicence),
            "other" => Ok(Self::Other),
            _ => Err(invalid("invalid credential_kind")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Pending,
    Verified,
    Rejected,
}

impl VerificationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Verified => "verified",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "verified" => Ok(Self::Verified),
            "rejected" => Ok(Self::Rejected),
            _ => Err(invalid(
                "verification_status must be pending, verified, or rejected",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialAlertLevel {
    Current,
    ExpiringSoon,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentCategory {
    Injury,
    MedicationError,
    BehaviourSupport,
    AbuseOrNeglect,
    UnauthorisedRestrictivePractice,
    MissingParticipant,
    NearMiss,
    Other,
}

impl IncidentCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Injury => "injury",
            Self::MedicationError => "medication_error",
            Self::BehaviourSupport => "behaviour_support",
            Self::AbuseOrNeglect => "abuse_or_neglect",
            Self::UnauthorisedRestrictivePractice => "unauthorised_restrictive_practice",
            Self::MissingParticipant => "missing_participant",
            Self::NearMiss => "near_miss",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "injury" => Ok(Self::Injury),
            "medication_error" => Ok(Self::MedicationError),
            "behaviour_support" => Ok(Self::BehaviourSupport),
            "abuse_or_neglect" => Ok(Self::AbuseOrNeglect),
            "unauthorised_restrictive_practice" => Ok(Self::UnauthorisedRestrictivePractice),
            "missing_participant" => Ok(Self::MissingParticipant),
            "near_miss" => Ok(Self::NearMiss),
            "other" => Ok(Self::Other),
            _ => Err(invalid("invalid incident category")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl IncidentSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "critical" => Ok(Self::Critical),
            _ => Err(invalid("severity must be low, medium, high, or critical")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentStatus {
    Open,
    Investigating,
    Escalated,
    Closed,
}

impl IncidentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Investigating => "investigating",
            Self::Escalated => "escalated",
            Self::Closed => "closed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "open" => Ok(Self::Open),
            "investigating" => Ok(Self::Investigating),
            "escalated" => Ok(Self::Escalated),
            "closed" => Ok(Self::Closed),
            _ => Err(invalid(
                "incident status must be open, investigating, escalated, or closed",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardsFramework {
    NdisPracticeStandards,
    AgedCareQualityStandards,
}

impl StandardsFramework {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NdisPracticeStandards => "ndis_practice_standards",
            Self::AgedCareQualityStandards => "aged_care_quality_standards",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "ndis_practice_standards" => Ok(Self::NdisPracticeStandards),
            "aged_care_quality_standards" => Ok(Self::AgedCareQualityStandards),
            _ => Err(invalid(
                "standard_framework must be ndis_practice_standards or aged_care_quality_standards",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Draft,
    Verified,
    Archived,
}

impl EvidenceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Verified => "verified",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "draft" => Ok(Self::Draft),
            "verified" => Ok(Self::Verified),
            "archived" => Ok(Self::Archived),
            _ => Err(invalid(
                "evidence status must be draft, verified, or archived",
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuCredentialView {
    pub id: Uuid,
    pub worker_id: Uuid,
    pub worker_name: String,
    pub credential_kind: CredentialKind,
    pub reference_number: Option<String>,
    pub issued_on: Option<String>,
    pub expires_on: Option<String>,
    pub mandatory: bool,
    pub verification_status: VerificationStatus,
    pub alert_level: CredentialAlertLevel,
    pub document_ref: Option<String>,
    pub notes: Option<String>,
    pub verified_by: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuIncidentView {
    pub id: Uuid,
    pub client_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub worker_id: Option<Uuid>,
    pub program: Program,
    pub category: IncidentCategory,
    pub severity: IncidentSeverity,
    pub occurred_at: String,
    pub summary: String,
    pub immediate_actions: Option<String>,
    pub witness_notes: Option<String>,
    pub potentially_reportable: bool,
    pub reportability_confirmed_by: Option<String>,
    pub escalated_to: Option<String>,
    pub status: IncidentStatus,
    pub follow_up_notes: Option<String>,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuEvidenceView {
    pub id: Uuid,
    pub standard_framework: StandardsFramework,
    pub standard_code: String,
    pub title: String,
    pub description: Option<String>,
    pub document_ref: Option<String>,
    pub linked_incident_id: Option<Uuid>,
    pub linked_worker_id: Option<Uuid>,
    pub status: EvidenceStatus,
    pub recorded_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportabilityTriageDraft {
    pub potentially_reportable: bool,
    pub suggested_window: String,
    pub reasons: Vec<String>,
    pub next_steps: Vec<String>,
    pub disclaimer: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateOnboardingInput {
    pub onboarding_stage: OnboardingStage,
    #[serde(default)]
    pub induction_checklist: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCredentialInput {
    pub credential_kind: CredentialKind,
    pub reference_number: Option<String>,
    pub issued_on: Option<String>,
    pub expires_on: Option<String>,
    #[serde(default = "default_true")]
    pub mandatory: bool,
    pub document_ref: Option<String>,
    pub notes: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyCredentialInput {
    pub verification_status: VerificationStatus,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewIncidentInput {
    pub client_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub worker_id: Option<Uuid>,
    pub program: Program,
    pub category: IncidentCategory,
    pub severity: IncidentSeverity,
    pub occurred_at: String,
    pub summary: String,
    pub immediate_actions: Option<String>,
    pub witness_notes: Option<String>,
    #[serde(default)]
    pub potentially_reportable: bool,
    pub escalated_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateIncidentInput {
    pub status: IncidentStatus,
    pub escalated_to: Option<String>,
    pub follow_up_notes: Option<String>,
    #[serde(default)]
    pub confirm_reportable: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriageIncidentInput {
    pub program: Program,
    pub category: IncidentCategory,
    pub severity: IncidentSeverity,
    pub summary: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewEvidenceInput {
    pub standard_framework: StandardsFramework,
    pub standard_code: String,
    pub title: String,
    pub description: Option<String>,
    pub document_ref: Option<String>,
    pub linked_incident_id: Option<Uuid>,
    pub linked_worker_id: Option<Uuid>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewEvidenceInput {
    pub status: EvidenceStatus,
}

/// Evaluate whether a credential is current, expiring within 30 days, or expired.
pub fn evaluate_credential_alert(expires_on: Option<Date>, today: Date) -> CredentialAlertLevel {
    let Some(exp) = expires_on else {
        return CredentialAlertLevel::Current;
    };
    if exp < today {
        CredentialAlertLevel::Expired
    } else if exp <= today + Duration::days(30) {
        CredentialAlertLevel::ExpiringSoon
    } else {
        CredentialAlertLevel::Current
    }
}

/// Draft-only reportability triage check for NDIS Quality & Safeguards Commission and Aged Care SIRS.
/// Never constitutes legal advice and never auto-submits statutory notifications.
pub fn triage_incident_reportability(input: &TriageIncidentInput) -> ReportabilityTriageDraft {
    let mut reasons = Vec::new();
    let mut potentially_reportable = false;

    if matches!(
        input.category,
        IncidentCategory::AbuseOrNeglect
            | IncidentCategory::UnauthorisedRestrictivePractice
            | IncidentCategory::MissingParticipant
    ) {
        potentially_reportable = true;
        reasons.push(format!(
            "Category '{}' is commonly a reportable-incident trigger under NDIS Commission / Aged Care SIRS rules.",
            input.category.as_str().replace('_', " ")
        ));
    }

    if matches!(
        input.severity,
        IncidentSeverity::High | IncidentSeverity::Critical
    ) {
        potentially_reportable = true;
        reasons.push(format!(
            "Severity '{}' requires urgent coordinator review for potential 24-hour statutory notification.",
            input.severity.as_str()
        ));
    }

    let lower = input.summary.to_ascii_lowercase();
    if lower.contains("hospital") || lower.contains("police") || lower.contains("unlawful") {
        potentially_reportable = true;
        reasons.push(
            "Incident summary mentions hospitalisation, police involvement, or unlawful contact."
                .into(),
        );
    }

    let suggested_window = if potentially_reportable {
        match input.program {
            Program::Ndis => "Review immediately — NDIS reportable incidents generally require 24-hour (or 5-business-day for unauthorised restrictive practice) notification once confirmed by management.".into(),
            Program::SupportAtHome | Program::Chsp => "Review immediately — Aged Care SIRS Priority 1 incidents generally require 24-hour notification once confirmed by management.".into(),
        }
    } else {
        "Internal incident follow-up and preventive review; monitor for escalation triggers.".into()
    };

    let next_steps = if potentially_reportable {
        vec![
            "Ensure participant immediate safety and medical support.".into(),
            "Escalate to an authorised coordinator or manager to confirm statutory reportability.".into(),
            "Prepare structured incident report for manual submission via the relevant Commission portal if confirmed.".into(),
        ]
    } else {
        vec![
            "Record immediate actions and witness notes.".into(),
            "Assign follow-up preventive action and link audit evidence if applicable.".into(),
        ]
    };

    ReportabilityTriageDraft {
        potentially_reportable,
        suggested_window,
        reasons,
        next_steps,
        disclaimer: "Draft triage guidance only — NOT legal advice and NOT submitted to any regulator. An authorised manager must confirm statutory reportability and submit manually via the official portal.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn credential_alert_distinguishes_expired_expiring_and_current() {
        let today = date!(2026 - 12 - 10);
        assert_eq!(
            evaluate_credential_alert(Some(date!(2026 - 12 - 09)), today),
            CredentialAlertLevel::Expired
        );
        assert_eq!(
            evaluate_credential_alert(Some(date!(2026 - 12 - 25)), today),
            CredentialAlertLevel::ExpiringSoon
        );
        assert_eq!(
            evaluate_credential_alert(Some(date!(2027 - 06 - 01)), today),
            CredentialAlertLevel::Current
        );
        assert_eq!(
            evaluate_credential_alert(None, today),
            CredentialAlertLevel::Current
        );
    }

    #[test]
    fn reportability_triage_flags_high_risk_categories_as_draft_only() {
        let draft = triage_incident_reportability(&TriageIncidentInput {
            program: Program::Ndis,
            category: IncidentCategory::UnauthorisedRestrictivePractice,
            severity: IncidentSeverity::High,
            summary: "Unplanned restraint used during community outing.".into(),
        });
        assert!(draft.potentially_reportable);
        assert!(draft.disclaimer.contains("NOT legal advice"));
        assert!(!draft.reasons.is_empty());

        let low = triage_incident_reportability(&TriageIncidentInput {
            program: Program::SupportAtHome,
            category: IncidentCategory::NearMiss,
            severity: IncidentSeverity::Low,
            summary: "Wet floor spotted and dried immediately.".into(),
        });
        assert!(!low.potentially_reportable);
    }
}

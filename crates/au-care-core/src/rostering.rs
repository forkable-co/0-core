//! Pure domain models and scheduling logic for Australian NDIS & Aged Care shift rostering,
//! explainable worker ranking, staffing-ratio checks, shift progress note checks, and
//! exception-based timesheets.
use crate::Result;
use crate::model::{Program, invalid};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShiftKind {
    OneToOne,
    MultiWorker,
    Group,
    SilHouse,
}

impl ShiftKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OneToOne => "one_to_one",
            Self::MultiWorker => "multi_worker",
            Self::Group => "group",
            Self::SilHouse => "sil_house",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "one_to_one" => Ok(Self::OneToOne),
            "multi_worker" => Ok(Self::MultiWorker),
            "group" => Ok(Self::Group),
            "sil_house" => Ok(Self::SilHouse),
            _ => Err(invalid(
                "shift_kind must be one_to_one, multi_worker, group, or sil_house",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShiftStatus {
    Open,
    Offered,
    Assigned,
    InProgress,
    Completed,
    Cancelled,
}

impl ShiftStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Offered => "offered",
            Self::Assigned => "assigned",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "open" => Ok(Self::Open),
            "offered" => Ok(Self::Offered),
            "assigned" => Ok(Self::Assigned),
            "in_progress" => Ok(Self::InProgress),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(invalid("invalid shift status")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignmentStatus {
    Offered,
    Assigned,
    Declined,
    SwapRequested,
    Completed,
}

impl AssignmentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offered => "offered",
            Self::Assigned => "assigned",
            Self::Declined => "declined",
            Self::SwapRequested => "swap_requested",
            Self::Completed => "completed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "offered" => Ok(Self::Offered),
            "assigned" => Ok(Self::Assigned),
            "declined" => Ok(Self::Declined),
            "swap_requested" => Ok(Self::SwapRequested),
            "completed" => Ok(Self::Completed),
            _ => Err(invalid("invalid assignment status")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimesheetStatus {
    Pending,
    Approved,
    Rejected,
}

impl TimesheetStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "approved" => Ok(Self::Approved),
            "rejected" => Ok(Self::Rejected),
            _ => Err(invalid(
                "timesheet status must be pending, approved, or rejected",
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuWorker {
    pub id: Uuid,
    pub subject: Option<String>,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub suburb: Option<String>,
    pub state: Option<String>,
    pub postcode: Option<String>,
    pub skills: Vec<String>,
    pub max_weekly_hours: i32,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShiftAssignmentView {
    pub id: Uuid,
    pub shift_id: Uuid,
    pub worker_id: Uuid,
    pub worker_name: String,
    pub status: AssignmentStatus,
    pub wave: i32,
    pub match_score: i32,
    pub match_reasons: Vec<String>,
    pub clock_in_at: Option<String>,
    pub clock_out_at: Option<String>,
    pub location_confirmed: bool,
    pub travel_km: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuShiftView {
    pub id: Uuid,
    pub program: Program,
    pub shift_kind: ShiftKind,
    pub title: String,
    pub location_suburb: Option<String>,
    pub location_postcode: Option<String>,
    pub starts_at: String,
    pub ends_at: String,
    pub duration_minutes: i64,
    pub required_workers: i32,
    pub required_skills: Vec<String>,
    pub client_ids: Vec<Uuid>,
    pub status: ShiftStatus,
    pub notes: Option<String>,
    pub assignments: Vec<ShiftAssignmentView>,
    pub ratio_warning: Option<String>,
    pub note_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShiftNote {
    pub id: Uuid,
    pub shift_id: Uuid,
    pub client_id: Option<Uuid>,
    pub worker_id: Option<Uuid>,
    pub worker_name: Option<String>,
    pub body: String,
    pub mood_observation: Option<String>,
    pub goals_addressed: Option<String>,
    pub confirmed_by_worker: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuTimesheetView {
    pub id: Uuid,
    pub shift_id: Uuid,
    pub shift_title: String,
    pub assignment_id: Uuid,
    pub worker_id: Uuid,
    pub worker_name: String,
    pub rostered_minutes: i32,
    pub actual_minutes: i32,
    pub variance_minutes: i32,
    pub travel_km: f64,
    pub exceptions: Vec<String>,
    pub status: TimesheetStatus,
    pub reviewed_by: Option<String>,
    pub reviewed_at: Option<String>,
    pub review_note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkerRank {
    pub worker_id: Uuid,
    pub full_name: String,
    pub eligible: bool,
    pub score: i32,
    pub weekly_hours_before: f64,
    pub weekly_hours_after: f64,
    pub max_weekly_hours: i32,
    pub reasons: Vec<String>,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BulkFillOutcome {
    pub filled: Vec<BulkFillEntry>,
    pub skipped: Vec<BulkFillSkip>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BulkFillEntry {
    pub shift_id: Uuid,
    pub worker_id: Uuid,
    pub worker_name: String,
    pub status: AssignmentStatus,
    pub score: i32,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BulkFillSkip {
    pub shift_id: Uuid,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteCheckDraft {
    pub ready: bool,
    pub suggestions: Vec<String>,
    pub disclaimer: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAuWorker {
    pub subject: Option<String>,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub suburb: Option<String>,
    pub state: Option<String>,
    pub postcode: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    pub max_weekly_hours: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAuShift {
    pub program: Program,
    pub shift_kind: ShiftKind,
    pub title: String,
    pub location_suburb: Option<String>,
    pub location_postcode: Option<String>,
    pub starts_at: String,
    pub ends_at: String,
    pub required_workers: Option<i32>,
    #[serde(default)]
    pub required_skills: Vec<String>,
    #[serde(default)]
    pub client_ids: Vec<Uuid>,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignWorkerInput {
    pub worker_id: Uuid,
    /// `assigned` (direct assign) or `offered` (wave offer). Defaults to `assigned`.
    pub status: Option<AssignmentStatus>,
    pub wave: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkFillInput {
    pub shift_ids: Vec<Uuid>,
    /// `assigned` or `offered`. Defaults to `offered` so coordinators/workers confirm.
    pub mode: Option<AssignmentStatus>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockInInput {
    #[serde(default)]
    pub location_confirmed: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockOutInput {
    #[serde(default)]
    pub travel_km: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewShiftNote {
    pub client_id: Option<Uuid>,
    pub worker_id: Option<Uuid>,
    pub body: String,
    pub mood_observation: Option<String>,
    pub goals_addressed: Option<String>,
    #[serde(default = "default_true")]
    pub confirmed_by_worker: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteCheckInput {
    pub body: String,
    pub mood_observation: Option<String>,
    pub goals_addressed: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewTimesheetInput {
    pub status: TimesheetStatus,
    pub review_note: Option<String>,
}

/// Start (inclusive) and end (exclusive) of the Monday-anchored week containing `dt`,
/// expressed in `dt`'s own UTC offset. Weekly hours are bucketed to this fixed window
/// so the cap check (and its explainability text) is reproducible for every shift in a
/// week, rather than summing a sliding window centred on each shift. Note: the boundary
/// is midnight in the stored offset, not a localised AU civil week.
fn containing_week(dt: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    let days_from_monday = i64::from(dt.weekday().number_days_from_monday());
    let monday = dt.date() - Duration::days(days_from_monday);
    let start = monday.midnight().assume_offset(dt.offset());
    (start, start + Duration::days(7))
}

/// Half-open interval overlap check: `[a_start, a_end)` overlaps `[b_start, b_end)`.
pub fn intervals_overlap(
    a_start: OffsetDateTime,
    a_end: OffsetDateTime,
    b_start: OffsetDateTime,
    b_end: OffsetDateTime,
) -> bool {
    a_start < b_end && b_start < a_end
}

/// Existing shift window for clash & weekly-hour calculations.
#[derive(Clone, Debug)]
pub struct BusyShift {
    pub shift_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
}

/// Target shift criteria for explainable worker ranking.
#[derive(Clone, Copy, Debug)]
pub struct ShiftMatchSpec<'a> {
    pub shift_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub required_skills: &'a [String],
    pub location_suburb: Option<&'a str>,
    pub location_postcode: Option<&'a str>,
}

/// Rank candidate workers for a shift with explicit, explainable reasons and hard clash blockers.
pub fn rank_workers_for_shift(
    spec: &ShiftMatchSpec<'_>,
    workers: &[AuWorker],
    busy_by_worker: &std::collections::HashMap<Uuid, Vec<BusyShift>>,
) -> Vec<WorkerRank> {
    let shift_hours = ((spec.ends_at - spec.starts_at).whole_minutes().max(0) as f64) / 60.0;
    let mut ranked = Vec::with_capacity(workers.len());

    for w in workers.iter().filter(|w| w.active) {
        let mut score: i32 = 50;
        let mut reasons = Vec::new();
        let mut blockers = Vec::new();

        let busy = busy_by_worker.get(&w.id).map(Vec::as_slice).unwrap_or(&[]);
        let (week_start, week_end) = containing_week(spec.starts_at);
        let mut week_hours = 0.0;
        for b in busy {
            if b.shift_id == spec.shift_id {
                blockers.push("Already assigned to this shift".into());
                continue;
            }
            if intervals_overlap(spec.starts_at, spec.ends_at, b.starts_at, b.ends_at) {
                blockers.push("Clashes with an overlapping shift".into());
            }
            // Only hours inside the target shift's own week count toward the weekly cap.
            if b.starts_at >= week_start && b.starts_at < week_end {
                week_hours += ((b.ends_at - b.starts_at).whole_minutes().max(0) as f64) / 60.0;
            }
        }

        let after_hours = week_hours + shift_hours;
        if after_hours > f64::from(w.max_weekly_hours) {
            blockers.push(format!(
                "Exceeds weekly cap ({after_hours:.1}h > {}h max)",
                w.max_weekly_hours
            ));
        } else {
            score += 10;
            reasons.push(format!(
                "Within weekly hour cap ({after_hours:.1}h / {}h)",
                w.max_weekly_hours
            ));
        }

        if !spec.required_skills.is_empty() {
            let worker_skills: Vec<String> =
                w.skills.iter().map(|s| s.to_ascii_lowercase()).collect();
            let mut matched = 0;
            let mut missing = Vec::new();
            for req in spec.required_skills {
                if worker_skills.contains(&req.to_ascii_lowercase()) {
                    matched += 1;
                } else {
                    missing.push(req.clone());
                }
            }
            if missing.is_empty() {
                score += matched * 20;
                reasons.push(format!("Matches all {matched} required skill(s)"));
            } else {
                blockers.push(format!("Missing required skill(s): {}", missing.join(", ")));
            }
        } else {
            reasons.push("No specialised skill restriction".into());
        }

        if let (Some(ws), Some(ss)) = (w.suburb.as_deref(), spec.location_suburb)
            && ws.eq_ignore_ascii_case(ss)
        {
            score += 20;
            reasons.push(format!("Local suburb match ({ss})"));
        } else if let (Some(wp), Some(sp)) = (w.postcode.as_deref(), spec.location_postcode)
            && wp == sp
        {
            score += 15;
            reasons.push(format!("Same postcode ({sp})"));
        } else if let (Some(wp), Some(sp)) = (w.postcode.as_deref(), spec.location_postcode)
            && wp.len() >= 2
            && sp.len() >= 2
            && wp[..2] == sp[..2]
        {
            score += 8;
            reasons.push("Nearby postcode area".into());
        }

        let eligible = blockers.is_empty();
        if !eligible {
            score = 0;
        }
        ranked.push(WorkerRank {
            worker_id: w.id,
            full_name: w.full_name.clone(),
            eligible,
            score,
            weekly_hours_before: (week_hours * 10.0).round() / 10.0,
            weekly_hours_after: (after_hours * 10.0).round() / 10.0,
            max_weekly_hours: w.max_weekly_hours,
            reasons,
            blockers,
        });
    }

    ranked.sort_by(|a, b| {
        b.eligible
            .cmp(&a.eligible)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.full_name.cmp(&b.full_name))
    });
    ranked
}

/// Check whether a shift currently satisfies its configured staffing ratio.
pub fn staffing_ratio_warning(
    kind: ShiftKind,
    required_workers: i32,
    assigned_workers: usize,
    client_count: usize,
) -> Option<String> {
    let req = usize::try_from(required_workers.max(1)).unwrap_or(1);
    if assigned_workers < req {
        return Some(format!(
            "Under-staffed: {assigned_workers}/{req} worker(s) assigned"
        ));
    }
    if kind == ShiftKind::MultiWorker && req < 2 {
        return Some("Multi-worker shift should require at least 2 workers".into());
    }
    if kind == ShiftKind::SilHouse && client_count > 3 && assigned_workers < 2 {
        return Some(format!(
            "SIL house ratio check: {client_count} residents with only {assigned_workers} worker"
        ));
    }
    None
}

/// Detect exception flags for supervisor exception-based timesheet review.
pub fn compute_timesheet_exceptions(
    rostered_minutes: i32,
    actual_minutes: i32,
    clock_in_delay_minutes: i32,
    has_progress_note: bool,
    location_confirmed: bool,
) -> Vec<String> {
    let mut flags = Vec::new();
    if (actual_minutes - rostered_minutes).abs() >= 15 {
        flags.push(format!(
            "duration_variance ({:+} min)",
            actual_minutes - rostered_minutes
        ));
    }
    if clock_in_delay_minutes > 15 {
        flags.push(format!("late_clock_in (+{clock_in_delay_minutes} min)"));
    }
    if !has_progress_note {
        flags.push("missing_progress_note".into());
    }
    if !location_confirmed {
        flags.push("location_unconfirmed".into());
    }
    flags
}

/// Deterministic completeness check for a worker's shift progress note.
/// Draft-only suggestions — never invents facts or edits text without worker confirmation.
pub fn check_shift_note_draft(input: &NoteCheckInput) -> NoteCheckDraft {
    let mut suggestions = Vec::new();
    let trimmed = input.body.trim();
    if trimmed.len() < 30 {
        suggestions.push(
            "Add brief detail on supports delivered and how the participant responded during the shift."
                .into(),
        );
    }
    if input
        .mood_observation
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        suggestions.push("Record a wellbeing or mood observation if relevant to the visit.".into());
    }
    if input
        .goals_addressed
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        suggestions.push("Note which care plan goal or routine was supported.".into());
    }
    NoteCheckDraft {
        ready: suggestions.is_empty(),
        suggestions,
        disclaimer: "Draft completeness check only. Review and confirm your own observations before saving; nothing is invented or auto-submitted.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use time::macros::datetime;

    #[test]
    fn worker_ranking_blocks_clashes_and_ranks_skills_and_suburb() {
        let w1 = AuWorker {
            id: Uuid::new_v4(),
            subject: None,
            full_name: "Aroha Local".into(),
            phone: None,
            email: None,
            suburb: Some("Parramatta".into()),
            state: Some("NSW".into()),
            postcode: Some("2150".into()),
            skills: vec!["personal_care".into(), "sil".into()],
            max_weekly_hours: 38,
            active: true,
        };
        let w2 = AuWorker {
            id: Uuid::new_v4(),
            subject: None,
            full_name: "Ben Clashed".into(),
            phone: None,
            email: None,
            suburb: Some("Parramatta".into()),
            state: Some("NSW".into()),
            postcode: Some("2150".into()),
            skills: vec!["personal_care".into(), "sil".into()],
            max_weekly_hours: 38,
            active: true,
        };
        let mut busy = HashMap::new();
        busy.insert(
            w2.id,
            vec![BusyShift {
                shift_id: Uuid::new_v4(),
                starts_at: datetime!(2026-12-10 09:30 UTC),
                ends_at: datetime!(2026-12-10 11:30 UTC),
            }],
        );
        let req_skills = vec!["personal_care".into(), "sil".into()];
        let spec = ShiftMatchSpec {
            shift_id: Uuid::new_v4(),
            starts_at: datetime!(2026-12-10 09:00 UTC),
            ends_at: datetime!(2026-12-10 12:00 UTC),
            required_skills: &req_skills,
            location_suburb: Some("Parramatta"),
            location_postcode: Some("2150"),
        };
        let ranked = rank_workers_for_shift(&spec, &[w1.clone(), w2.clone()], &busy);
        assert_eq!(ranked[0].worker_id, w1.id);
        assert!(ranked[0].eligible);
        assert!(ranked[0].score > 80);
        assert!(!ranked[1].eligible);
        assert!(ranked[1].blockers[0].contains("Clashes"));
    }

    #[test]
    fn timesheet_exceptions_flag_variance_and_missing_notes() {
        let flags = compute_timesheet_exceptions(180, 210, 20, false, false);
        assert!(flags.iter().any(|f| f.starts_with("duration_variance")));
        assert!(flags.iter().any(|f| f.starts_with("late_clock_in")));
        assert!(flags.contains(&"missing_progress_note".to_string()));
        assert!(flags.contains(&"location_unconfirmed".to_string()));

        let clean = compute_timesheet_exceptions(180, 185, 5, true, true);
        assert!(clean.is_empty());
    }

    #[test]
    fn staffing_ratio_catches_understaffed_and_sil_house() {
        assert!(staffing_ratio_warning(ShiftKind::OneToOne, 1, 0, 1).is_some());
        assert!(staffing_ratio_warning(ShiftKind::SilHouse, 1, 1, 4).is_some());
        assert!(staffing_ratio_warning(ShiftKind::OneToOne, 1, 1, 1).is_none());
    }
}

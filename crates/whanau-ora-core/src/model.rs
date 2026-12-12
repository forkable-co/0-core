use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use time::{Date, OffsetDateTime, macros::format_description};
use uuid::Uuid;

pub const STATUSES: [&str; 3] = ["Not started", "In progress", "Completed"];
pub const COMPLETED_WITH: [&str; 3] = [
    "By whānau",
    "By whānau with navigator support",
    "By navigator with whānau",
];
pub const MAX_MONEY: i64 = 10_000_000_000;

pub fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}
pub fn text(value: &str, label: &str, max: usize) -> Result<()> {
    if value.trim().is_empty()
        || value.len() > max
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(invalid(format!(
            "{label} is required (maximum {max} characters)"
        )));
    }
    Ok(())
}
pub fn date(value: &str) -> Result<Date> {
    Date::parse(value, format_description!("[year]-[month]-[day]"))
        .map_err(|_| invalid("date must be YYYY-MM-DD"))
}
pub fn money(value: i64) -> Result<()> {
    if !(1..=MAX_MONEY).contains(&value) {
        return Err(invalid(
            "amount must be positive integer NZD cents within the supported limit",
        ));
    }
    Ok(())
}
fn indicator(value: u8) -> Result<()> {
    if !(1..=14).contains(&value) {
        return Err(invalid("choose an indicator from 1 to 14"));
    }
    Ok(())
}
fn status(value: &str) -> Result<()> {
    if !STATUSES.contains(&value) {
        return Err(invalid("invalid goal/action status"));
    }
    Ok(())
}
pub fn today() -> String {
    OffsetDateTime::now_utc().date().to_string()
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub subject: String,
    pub permissions: HashSet<String>,
}
impl Actor {
    pub fn require(&self, permission: &str) -> Result<()> {
        if !self.permissions.contains(permission) {
            return Err(Error::Forbidden(format!("requires {permission}")));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    pub subject: String,
    pub role: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Member {
    pub patient_id: Uuid,
    pub nhi: String,
    pub active: bool,
    pub engage_date: String,
    pub end_date: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Assessment {
    pub id: Uuid,
    pub kind: String,
    pub date: String,
    pub completed_with: String,
    pub scores: [Option<u8>; 14],
    pub narrative: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub id: Uuid,
    pub text: String,
    pub owner: String,
    pub due_date: Option<String>,
    pub status: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Goal {
    pub id: Uuid,
    pub text: String,
    pub indicator: u8,
    pub status: String,
    pub actions: Vec<Action>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Budget {
    pub id: Uuid,
    pub amount_cents: i64,
    pub start: String,
    pub end: String,
    pub treatment: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportingDocument {
    pub label: String,
    pub url: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Funding {
    pub id: Uuid,
    pub indicator: u8,
    pub goal_id: Option<Uuid>,
    pub amount_cents: i64,
    pub purpose: String,
    pub payment_method: String,
    pub needed_by: Option<String>,
    pub supporting_documents: Vec<SupportingDocument>,
    pub approver: String,
    pub requester: String,
    pub status: String,
    pub approved_cents: i64,
    pub paid_cents: i64,
    pub budget_id: Option<Uuid>,
    pub decision_note: String,
    #[serde(default)]
    pub payments: Vec<Payment>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Payment {
    pub amount_cents: i64,
    pub date: String,
    pub reference: String,
    pub actor: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: Uuid,
    pub text: String,
    pub actor: String,
    pub date: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub id: Uuid,
    pub name: String,
    pub navigator: String,
    pub relationship_group_id: Option<Uuid>,
    pub version: i64,
    pub members: Vec<Member>,
    pub access: Vec<Access>,
    pub assessments: Vec<Assessment>,
    pub goals: Vec<Goal>,
    pub budgets: Vec<Budget>,
    pub funding: Vec<Funding>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Participation {
        patient_id: Uuid,
        active: bool,
        date: String,
    },
    Access {
        subject: String,
        role: Option<String>,
    },
    Navigator {
        subject: String,
    },
    Assessment {
        id: Uuid,
        kind: String,
        date: String,
        completed_with: String,
        scores: [Option<u8>; 14],
        narrative: String,
        confirmed: bool,
    },
    Goal {
        id: Uuid,
        text: String,
        indicator: u8,
        status: String,
    },
    Action {
        goal_id: Uuid,
        id: Uuid,
        text: String,
        owner: String,
        due_date: Option<String>,
        status: String,
    },
    Budget {
        id: Uuid,
        amount_cents: i64,
        start: String,
        end: String,
        treatment: String,
    },
    Funding {
        id: Uuid,
        indicator: u8,
        goal_id: Option<Uuid>,
        amount_cents: i64,
        purpose: String,
        payment_method: String,
        needed_by: Option<String>,
        supporting_documents: Vec<SupportingDocument>,
        approver: String,
    },
    Submit {
        id: Uuid,
    },
    Decide {
        id: Uuid,
        decision: String,
        approved_cents: i64,
        budget_id: Option<Uuid>,
        comment: String,
    },
    Pay {
        id: Uuid,
        amount_cents: i64,
        date: String,
        reference: String,
    },
    Note {
        id: Uuid,
        text: String,
    },
}
impl Case {
    pub fn new(id: Uuid, name: String, actor: &Actor, member: Member) -> Result<Self> {
        actor.require("whanau.write")?;
        text(&name, "case name", 200)?;
        date(&member.engage_date)?;
        Ok(Self {
            id,
            name,
            navigator: actor.subject.clone(),
            relationship_group_id: None,
            version: 1,
            members: vec![member],
            access: vec![Access {
                subject: actor.subject.clone(),
                role: "navigator".into(),
            }],
            assessments: vec![],
            goals: vec![],
            budgets: vec![],
            funding: vec![],
            notes: vec![],
        })
    }
    pub fn has_role(&self, actor: &Actor, roles: &[&str]) -> bool {
        self.access
            .iter()
            .any(|a| a.subject == actor.subject && roles.contains(&a.role.as_str()))
    }
    pub fn can_read(&self, actor: &Actor) -> Result<()> {
        actor.require("whanau.read")?;
        if !self.has_role(actor, &["viewer", "navigator", "supervisor", "finance"]) {
            return Err(Error::Forbidden(
                "no explicit access to this whānau case".into(),
            ));
        }
        Ok(())
    }
    pub fn can_plan(&self, actor: &Actor) -> Result<()> {
        self.can_read(actor)?;
        actor.require("whanau.write")?;
        if !self.has_role(actor, &["navigator"]) {
            return Err(Error::Forbidden(
                "case navigator access required".into(),
            ));
        }
        Ok(())
    }
    pub fn enrol(&mut self, actor: &Actor, member: Member) -> Result<()> {
        self.can_plan(actor)?;
        date(&member.engage_date)?;
        if self
            .members
            .iter()
            .any(|m| m.patient_id == member.patient_id)
        {
            return Err(invalid("patient already has participation; use re-enable"));
        }
        if self.members.len() >= 100 {
            return Err(invalid("case member limit reached"));
        }
        self.members.push(member);
        Ok(())
    }
    pub fn apply(
        &mut self,
        actor: &Actor,
        command: Command,
    ) -> Result<Vec<(String, String)>> {
        self.can_read(actor)?;
        if !self.members.iter().any(|m| m.active)
            && matches!(
                command,
                Command::Assessment { .. }
                    | Command::Goal { .. }
                    | Command::Action { .. }
                    | Command::Funding { .. }
                    | Command::Submit { .. }
                    | Command::Note { .. }
            )
        {
            return Err(invalid(
                "re-enable a participant before creating new programme work",
            ));
        }
        let mut notifications = vec![];
        match command {
            Command::Access { subject, role } => {
                actor.require("whanau.admin")?;
                actor.require("iam.role.write")?;
                text(&subject, "staff subject", 200)?;
                if let Some(r) = &role
                    && !["viewer", "navigator", "supervisor", "finance"].contains(&r.as_str())
                {
                    return Err(invalid("unknown case role"));
                }
                if subject == self.navigator && role.as_deref() != Some("navigator") {
                    return Err(invalid(
                        "assign another navigator before changing the current navigator's access",
                    ));
                }
                self.access.retain(|a| a.subject != subject);
                if let Some(role) = role {
                    self.access.push(Access { subject, role });
                }
            }
            Command::Navigator { subject } => {
                self.can_plan(actor)?;
                if !self
                    .access
                    .iter()
                    .any(|a| a.subject == subject && a.role == "navigator")
                {
                    return Err(invalid("new navigator needs explicit navigator access"));
                }
                self.navigator = subject;
            }
            Command::Participation {
                patient_id,
                active,
                date: d,
            } => {
                self.can_plan(actor)?;
                date(&d)?;
                let m = self
                    .members
                    .iter_mut()
                    .find(|m| m.patient_id == patient_id)
                    .ok_or_else(|| invalid("patient is not a member"))?;
                if d < m.engage_date {
                    return Err(invalid("participation date precedes enrolment"));
                }
                m.active = active;
                m.end_date = if active { None } else { Some(d) };
            }
            Command::Assessment {
                id,
                kind,
                date: d,
                completed_with,
                scores,
                narrative,
                confirmed,
            } => {
                self.can_plan(actor)?;
                date(&d)?;
                if d > today() {
                    return Err(invalid("an assessment date cannot be in the future"));
                }
                if kind != "aim"
                    && self
                        .assessments
                        .iter()
                        .any(|a| a.kind == "baseline" && a.date > d)
                {
                    return Err(invalid("assessment precedes the recorded baseline"));
                }
                text(&narrative, "assessment narrative", 12000)?;
                if !self.members.iter().any(|m| m.active) {
                    return Err(invalid("no active participants"));
                }
                if !["baseline", "review", "exit", "aim"].contains(&kind.as_str())
                    || !COMPLETED_WITH.contains(&completed_with.as_str())
                {
                    return Err(invalid("invalid assessment kind or completed-with value"));
                }
                if !confirmed || scores.iter().any(|s| !matches!(s, Some(0..=4))) {
                    return Err(invalid(
                        "whānau must confirm all 14 responses; not a focus is 0, not missing",
                    ));
                }
                if self.assessments.iter().any(|a| a.id == id) {
                    return Err(invalid("assessments are immutable; create a new review"));
                }
                if kind == "baseline" && self.assessments.iter().any(|a| a.kind == "baseline") {
                    return Err(invalid("baseline already recorded"));
                }
                if kind != "baseline"
                    && kind != "aim"
                    && !self.assessments.iter().any(|a| a.kind == "baseline")
                {
                    return Err(invalid("record baseline before review or exit"));
                }
                self.assessments.push(Assessment {
                    id,
                    kind,
                    date: d,
                    completed_with,
                    scores,
                    narrative,
                });
            }
            Command::Goal {
                id,
                text: t,
                indicator: i,
                status: s,
            } => {
                self.can_plan(actor)?;
                text(&t, "goal", 2000)?;
                indicator(i)?;
                status(&s)?;
                if let Some(g) = self.goals.iter_mut().find(|g| g.id == id) {
                    g.text = t;
                    g.indicator = i;
                    g.status = s;
                } else {
                    self.goals.push(Goal {
                        id,
                        text: t,
                        indicator: i,
                        status: s,
                        actions: vec![],
                    });
                }
            }
            Command::Action {
                goal_id,
                id,
                text: t,
                owner,
                due_date,
                status: s,
            } => {
                self.can_plan(actor)?;
                text(&t, "action", 2000)?;
                text(&owner, "action owner", 200)?;
                status(&s)?;
                if let Some(d) = &due_date {
                    date(d)?;
                }
                let g = self
                    .goals
                    .iter_mut()
                    .find(|g| g.id == goal_id)
                    .ok_or_else(|| invalid("goal not found"))?;
                if let Some(a) = g.actions.iter_mut().find(|a| a.id == id) {
                    *a = Action {
                        id,
                        text: t,
                        owner,
                        due_date,
                        status: s,
                    };
                } else {
                    g.actions.push(Action {
                        id,
                        text: t,
                        owner,
                        due_date,
                        status: s,
                    });
                }
            }
            Command::Budget {
                id,
                amount_cents,
                start,
                end,
                treatment,
            } => {
                actor.require("whanau.admin")?;
                money(amount_cents)?;
                date(&start)?;
                date(&end)?;
                if start > end || treatment != "reserve_on_approval" {
                    return Err(invalid(
                        "choose a valid allocation period and reserve-on-approval treatment",
                    ));
                }
                if self
                    .budgets
                    .iter()
                    .any(|b| b.id != id && start <= b.end && end >= b.start)
                {
                    return Err(invalid("allocation periods must not overlap"));
                }
                let committed: i64 = self
                    .funding
                    .iter()
                    .filter(|f| f.budget_id == Some(id))
                    .map(|f| f.approved_cents)
                    .sum();
                if amount_cents < committed {
                    return Err(invalid("allocation cannot be reduced below commitments"));
                }
                if let Some(b) = self.budgets.iter_mut().find(|b| b.id == id) {
                    if committed > 0 && (start != b.start || end != b.end) {
                        return Err(invalid("cannot move a committed allocation period"));
                    }
                    *b = Budget {
                        id,
                        amount_cents,
                        start,
                        end,
                        treatment,
                    };
                } else {
                    self.budgets.push(Budget {
                        id,
                        amount_cents,
                        start,
                        end,
                        treatment,
                    });
                }
            }
            Command::Funding {
                id,
                indicator: i,
                goal_id,
                amount_cents,
                purpose,
                payment_method,
                needed_by,
                supporting_documents,
                approver,
            } => {
                self.can_plan(actor)?;
                actor.require("whanau.fund")?;
                indicator(i)?;
                money(amount_cents)?;
                text(&purpose, "funding purpose", 6000)?;
                text(&payment_method, "payment method", 200)?;
                if let Some(d) = &needed_by {
                    date(d)?;
                }
                if let Some(g) = goal_id
                    && !self.goals.iter().any(|v| v.id == g && v.indicator == i)
                {
                    return Err(invalid("goal must exist and match the selected indicator"));
                }
                if !self
                    .access
                    .iter()
                    .any(|a| a.subject == approver && a.role == "supervisor")
                    || approver == actor.subject
                {
                    return Err(invalid(
                        "choose a different nominated supervisor with case access",
                    ));
                }
                if supporting_documents.len() > 20 {
                    return Err(invalid("maximum 20 supporting links"));
                }
                for d in &supporting_documents {
                    text(&d.label, "document label", 200)?;
                    text(&d.url, "document URL", 2000)?;
                    if !(d.url.starts_with("https://")
                        || (d.url.starts_with('/') && !d.url.starts_with("//")))
                        || d.url.contains(['\r', '\n', '\\'])
                    {
                        return Err(invalid(
                            "supporting documents require an HTTPS or same-origin path",
                        ));
                    }
                }
                if let Some(f) = self.funding.iter_mut().find(|f| f.id == id) {
                    if f.requester != actor.subject
                        || !["draft", "more_information"].contains(&f.status.as_str())
                    {
                        return Err(invalid(
                            "only requester can edit a draft or information-requested funding item",
                        ));
                    }
                    f.indicator = i;
                    f.goal_id = goal_id;
                    f.amount_cents = amount_cents;
                    f.purpose = purpose;
                    f.payment_method = payment_method;
                    f.needed_by = needed_by;
                    f.supporting_documents = supporting_documents;
                    f.approver = approver;
                    f.status = "draft".into();
                } else {
                    self.funding.push(Funding {
                        id,
                        indicator: i,
                        goal_id,
                        amount_cents,
                        purpose,
                        payment_method,
                        needed_by,
                        supporting_documents,
                        approver,
                        requester: actor.subject.clone(),
                        status: "draft".into(),
                        approved_cents: 0,
                        paid_cents: 0,
                        budget_id: None,
                        decision_note: String::new(),
                        payments: vec![],
                    });
                }
            }
            Command::Submit { id } => {
                self.can_plan(actor)?;
                actor.require("whanau.fund")?;
                let f = self
                    .funding
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or_else(|| invalid("funding request not found"))?;
                if f.requester != actor.subject || f.status != "draft" {
                    return Err(invalid("only requester may submit a draft"));
                }
                f.status = "submitted".into();
                notifications.push((
                    f.approver.clone(),
                    "A discretionary funding request needs your decision".into(),
                ));
            }
            Command::Decide {
                id,
                decision,
                approved_cents,
                budget_id,
                comment,
            } => {
                actor.require("whanau.approve")?;
                if !self.has_role(actor, &["supervisor"]) {
                    return Err(Error::Forbidden(
                        "nominated supervisor case role required".into(),
                    ));
                }
                text(&comment, "decision comment", 4000)?;
                let f = self
                    .funding
                    .iter()
                    .find(|f| f.id == id)
                    .ok_or_else(|| invalid("funding request not found"))?;
                if f.approver != actor.subject || f.requester == actor.subject {
                    return Err(Error::Forbidden(
                        "only the nominated supervisor may decide; self-approval is prohibited"
                            .into(),
                    ));
                }
                if f.status != "submitted"
                    || !["approved", "declined", "more_information"].contains(&decision.as_str())
                {
                    return Err(invalid("request is not awaiting a valid decision"));
                }
                if decision == "approved" {
                    money(approved_cents)?;
                    if approved_cents > f.amount_cents {
                        return Err(invalid("approval cannot exceed request"));
                    }
                    let b = self
                        .budgets
                        .iter()
                        .find(|b| Some(b.id) == budget_id)
                        .ok_or_else(|| {
                            invalid("configure and choose an allocation before approval")
                        })?;
                    let d = today();
                    if d < b.start || d > b.end {
                        return Err(invalid("approval date is outside the allocation period"));
                    }
                    let reserved: i64 = self
                        .funding
                        .iter()
                        .filter(|r| r.budget_id == budget_id)
                        .map(|r| r.approved_cents)
                        .sum();
                    if reserved + approved_cents > b.amount_cents {
                        return Err(invalid("insufficient uncommitted allocation"));
                    }
                } else if approved_cents != 0 || budget_id.is_some() {
                    return Err(invalid(
                        "only an approval can commit an amount or allocation",
                    ));
                }
                let f = self
                    .funding
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or_else(|| invalid("request missing"))?;
                f.status = decision;
                f.approved_cents = approved_cents;
                f.budget_id = budget_id;
                f.decision_note = comment;
                notifications.push((
                    f.requester.clone(),
                    "A decision was recorded on your funding request".into(),
                ));
                if f.status == "approved" {
                    for a in &self.access {
                        if a.role == "finance" {
                            notifications.push((
                                a.subject.clone(),
                                "Approved discretionary funding awaits payment recording".into(),
                            ));
                        }
                    }
                }
            }
            Command::Pay {
                id,
                amount_cents,
                date: d,
                reference,
            } => {
                actor.require("whanau.finance")?;
                if !self.has_role(actor, &["finance"]) {
                    return Err(Error::Forbidden(
                        "case finance access required".into(),
                    ));
                }
                money(amount_cents)?;
                date(&d)?;
                text(&reference, "payment reference", 300)?;
                if d > today() {
                    return Err(invalid("actual payment cannot have a future date"));
                }
                let f = self
                    .funding
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or_else(|| invalid("request missing"))?;
                if f.status != "approved" || f.paid_cents + amount_cents > f.approved_cents {
                    return Err(invalid(
                        "payment exceeds approved remainder or request is not approved",
                    ));
                }
                f.paid_cents += amount_cents;
                f.payments.push(Payment {
                    amount_cents,
                    date: d,
                    reference,
                    actor: actor.subject.clone(),
                });
                if f.paid_cents == f.approved_cents {
                    f.status = "paid".into();
                }
            }
            Command::Note { id, text: t } => {
                self.can_plan(actor)?;
                text(&t, "note", 20000)?;
                if self.notes.iter().any(|n| n.id == id) {
                    return Err(invalid("note already exists"));
                }
                self.notes.push(Note {
                    id,
                    text: t,
                    actor: actor.subject.clone(),
                    date: today(),
                });
            }
        }
        if self.assessments.len() > 500
            || self.goals.len() > 200
            || self.funding.len() > 1000
            || self.access.len() > 100
            || self.notes.len() > 1000
        {
            return Err(invalid(
                "case size limit reached; archive through an administrator",
            ));
        }
        Ok(notifications)
    }
}

// Fixture builders are test-only and deliberately fail fast if their setup is invalid.
#![allow(clippy::unwrap_used)]
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;
use whanau_ora_core::{reporting, reporting::ReportRow, suggestions, *};

fn actor(subject: &str) -> Actor {
    Actor {
        subject: subject.into(),
        permissions: [
            "whanau.read",
            "whanau.write",
            "whanau.fund",
            "whanau.approve",
            "whanau.finance",
            "whanau.admin",
            "whanau.report",
            "whanau.workforce",
            "iam.role.write",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    }
}
fn case() -> Case {
    Case::new(
        Uuid::new_v4(),
        "Synthetic whānau test".into(),
        &actor("navigator"),
        Member {
            patient_id: Uuid::new_v4(),
            nhi: "SYNTHETIC".into(),
            active: true,
            engage_date: "2026-01-01".into(),
            end_date: None,
        },
    )
    .unwrap()
}
fn access(c: &mut Case, subject: &str, role: &str) {
    c.apply(
        &actor("navigator"),
        Command::Access {
            subject: subject.into(),
            role: Some(role.into()),
        },
    )
    .unwrap();
}
fn budget(c: &mut Case) -> Uuid {
    let id = Uuid::new_v4();
    c.apply(
        &actor("navigator"),
        Command::Budget {
            id,
            amount_cents: 10000,
            start: "2000-01-01".into(),
            end: "2099-12-31".into(),
            treatment: "reserve_on_approval".into(),
        },
    )
    .unwrap();
    id
}
fn request(c: &mut Case, amount: i64) -> Uuid {
    let id = Uuid::new_v4();
    c.apply(
        &actor("navigator"),
        Command::Funding {
            id,
            indicator: 1,
            goal_id: None,
            amount_cents: amount,
            purpose: "Synthetic support purpose".into(),
            payment_method: "Invoice".into(),
            needed_by: None,
            supporting_documents: vec![],
            approver: "supervisor".into(),
        },
    )
    .unwrap();
    c.apply(&actor("navigator"), Command::Submit { id })
        .unwrap();
    id
}
fn decide(id: Uuid, b: Uuid, amount: i64) -> Command {
    Command::Decide {
        id,
        decision: "approved".into(),
        approved_cents: amount,
        budget_id: Some(b),
        comment: "Reviewed synthetic evidence".into(),
    }
}
#[test]
fn permission_alone_never_reveals_a_case() {
    let c = case();
    assert!(c.can_read(&actor("stranger")).is_err());
}
#[test]
fn access_without_platform_permission_is_insufficient() {
    let c = case();
    let a = Actor {
        subject: "navigator".into(),
        permissions: HashSet::new(),
    };
    assert!(c.can_read(&a).is_err());
}
#[test]
fn disable_and_reenable_preserve_everything() {
    let mut c = case();
    let p = c.members[0].patient_id;
    c.apply(
        &actor("navigator"),
        Command::Note {
            id: Uuid::new_v4(),
            text: "Synthetic note".into(),
        },
    )
    .unwrap();
    c.apply(
        &actor("navigator"),
        Command::Participation {
            patient_id: p,
            active: false,
            date: "2026-02-01".into(),
        },
    )
    .unwrap();
    assert_eq!(c.notes.len(), 1);
    assert!(!c.members[0].active);
    assert!(
        c.apply(
            &actor("navigator"),
            Command::Note {
                id: Uuid::new_v4(),
                text: "Must not save".into()
            }
        )
        .is_err()
    );
    c.apply(
        &actor("navigator"),
        Command::Participation {
            patient_id: p,
            active: true,
            date: "2026-03-01".into(),
        },
    )
    .unwrap();
    assert!(c.members[0].active);
    assert_eq!(c.notes.len(), 1);
}
#[test]
fn membership_does_not_change_case_access() {
    let mut c = case();
    let before = c.access.len();
    let pid = Uuid::new_v4();
    c.enrol(
        &actor("navigator"),
        Member {
            patient_id: pid,
            nhi: "SYNTHETIC2".into(),
            active: true,
            engage_date: "2026-01-01".into(),
            end_date: None,
        },
    )
    .unwrap();
    assert_eq!(c.members.len(), 2);
    assert_eq!(c.access.len(), before);
}
#[test]
fn viewer_cannot_write_even_with_scope() {
    let mut c = case();
    access(&mut c, "viewer", "viewer");
    assert!(
        c.apply(
            &actor("viewer"),
            Command::Note {
                id: Uuid::new_v4(),
                text: "No".into()
            }
        )
        .is_err()
    );
}
#[test]
fn supervisor_cannot_change_whanau_scores() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    assert!(
        c.apply(
            &actor("supervisor"),
            assessment(Uuid::new_v4(), true, [Some(2); 14])
        )
        .is_err()
    );
}
fn assessment(id: Uuid, confirmed: bool, scores: [Option<u8>; 14]) -> Command {
    Command::Assessment {
        id,
        kind: "baseline".into(),
        date: "2026-01-02".into(),
        completed_with: "By whānau".into(),
        scores,
        narrative: "Whānau-confirmed synthetic assessment".into(),
        confirmed,
    }
}
#[test]
fn assessment_requires_explicit_confirmation_and_all_responses() {
    let mut c = case();
    assert!(
        c.apply(
            &actor("navigator"),
            assessment(Uuid::new_v4(), false, [Some(2); 14])
        )
        .is_err()
    );
    let mut missing = [Some(2); 14];
    missing[2] = None;
    assert!(
        c.apply(
            &actor("navigator"),
            assessment(Uuid::new_v4(), true, missing)
        )
        .is_err()
    );
    assert!(
        c.apply(
            &actor("navigator"),
            assessment(Uuid::new_v4(), true, [Some(5); 14])
        )
        .is_err()
    );
}
#[test]
fn zero_is_preserved_and_baseline_is_immutable() {
    let mut c = case();
    let id = Uuid::new_v4();
    c.apply(&actor("navigator"), assessment(id, true, [Some(0); 14]))
        .unwrap();
    assert_eq!(c.assessments[0].scores, [Some(0); 14]);
    assert!(
        c.apply(&actor("navigator"), assessment(id, true, [Some(4); 14]))
            .is_err()
    );
    assert!(
        c.apply(
            &actor("navigator"),
            assessment(Uuid::new_v4(), true, [Some(4); 14])
        )
        .is_err()
    );
}
#[test]
fn a_case_has_no_default_budget() {
    assert!(case().budgets.is_empty());
}
#[test]
fn allocation_periods_must_not_overlap() {
    let mut c = case();
    budget(&mut c);
    assert!(
        c.apply(
            &actor("navigator"),
            Command::Budget {
                id: Uuid::new_v4(),
                amount_cents: 1,
                start: "2026-01-01".into(),
                end: "2026-02-01".into(),
                treatment: "reserve_on_approval".into()
            }
        )
        .is_err()
    );
}
#[test]
fn funding_requires_a_different_explicit_supervisor() {
    let mut c = case();
    let cmd = Command::Funding {
        id: Uuid::new_v4(),
        indicator: 1,
        goal_id: None,
        amount_cents: 1,
        purpose: "Test".into(),
        payment_method: "Invoice".into(),
        needed_by: None,
        supporting_documents: vec![],
        approver: "navigator".into(),
    };
    assert!(c.apply(&actor("navigator"), cmd).is_err());
}
#[test]
fn self_approval_and_non_nominated_approval_are_rejected() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    access(&mut c, "other", "supervisor");
    let b = budget(&mut c);
    let id = request(&mut c, 1000);
    assert!(c.apply(&actor("navigator"), decide(id, b, 1000)).is_err());
    assert!(c.apply(&actor("other"), decide(id, b, 1000)).is_err());
}
#[test]
fn approval_without_an_explicit_allocation_is_rejected() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    let id = request(&mut c, 1000);
    assert!(
        c.apply(&actor("supervisor"), decide(id, Uuid::new_v4(), 1000))
            .is_err()
    );
}
#[test]
fn requests_commit_only_on_approval_and_cannot_overallocate() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    let b = budget(&mut c);
    let first = request(&mut c, 8000);
    let second = request(&mut c, 8000);
    assert!(c.funding.iter().all(|f| f.approved_cents == 0));
    c.apply(&actor("supervisor"), decide(first, b, 8000))
        .unwrap();
    assert!(
        c.apply(&actor("supervisor"), decide(second, b, 8000))
            .is_err()
    );
    assert_eq!(
        c.funding.iter().map(|f| f.approved_cents).sum::<i64>(),
        8000
    );
}
#[test]
fn partial_payments_are_distinct_and_bounded() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    access(&mut c, "finance", "finance");
    let b = budget(&mut c);
    let id = request(&mut c, 1000);
    c.apply(&actor("supervisor"), decide(id, b, 1000)).unwrap();
    let pay = |amount| Command::Pay {
        id,
        amount_cents: amount,
        date: today(),
        reference: "Synthetic payment ledger reference".into(),
    };
    assert!(c.apply(&actor("navigator"), pay(500)).is_err());
    c.apply(&actor("finance"), pay(500)).unwrap();
    assert_eq!(c.funding[0].paid_cents, 500);
    assert_eq!(c.funding[0].status, "approved");
    assert!(c.apply(&actor("finance"), pay(501)).is_err());
    c.apply(&actor("finance"), pay(500)).unwrap();
    assert_eq!(c.funding[0].status, "paid");
    assert_eq!(c.funding[0].payments.len(), 2);
}
#[test]
fn committed_budget_cannot_shrink_or_move() {
    let mut c = case();
    access(&mut c, "supervisor", "supervisor");
    let b = budget(&mut c);
    let id = request(&mut c, 1000);
    c.apply(&actor("supervisor"), decide(id, b, 1000)).unwrap();
    assert!(
        c.apply(
            &actor("navigator"),
            Command::Budget {
                id: b,
                amount_cents: 999,
                start: "2000-01-01".into(),
                end: "2099-12-31".into(),
                treatment: "reserve_on_approval".into()
            }
        )
        .is_err()
    );
}
#[test]
fn report_catalog_preserves_all_supplied_columns() {
    let c = reporting::catalog().unwrap();
    assert_eq!(c.questions.len(), 14);
    assert_eq!(c.domains.len(), 7);
    assert_eq!(c.reports.len(), 8);
    assert_eq!(
        c.reports
            .iter()
            .find(|r| r.name == "Individual Report")
            .unwrap()
            .fields
            .len(),
        28
    );
    assert!(
        c.reports
            .iter()
            .find(|r| r.name == "Progression Report")
            .unwrap()
            .fields
            .iter()
            .any(|f| f.name == "offbrd_score")
    );
}
#[test]
fn unknown_reporting_fields_and_unowned_rows_are_rejected() {
    assert!(reporting::check_shape("Individual Report", &BTreeMap::new()).is_err());
    let v = BTreeMap::from([
        ("_provider".into(), "Synthetic provider".into()),
        ("_period_start".into(), "2026-01-01".into()),
        ("_period_end".into(), "2026-01-31".into()),
        ("unexpected".into(), "x".into()),
    ]);
    assert!(reporting::check_shape("Individual Report", &v).is_err());
}
#[test]
fn reporting_never_coerces_not_focus_to_a_score() {
    let r = ReportRow {
        id: Uuid::new_v4(),
        report: "Progression Report".into(),
        version: 1,
        values: BTreeMap::from([("curr_score".into(), "0".into())]),
    };
    assert!(
        reporting::validate(&[r])
            .unwrap()
            .iter()
            .any(|s| s.contains("not-a-focus"))
    );
}
#[test]
fn workforce_is_separate_from_case_data() {
    assert!(reporting::workforce("Nav Finance Report"));
    assert!(!reporting::workforce("Individual Report"));
    let s = serde_json::to_string(&case()).unwrap();
    assert!(!s.contains("salary"));
}
#[test]
fn unresolved_template_codes_and_transfer_definitions_block_final_export() {
    for (report, field, value) in [
        ("Nav Info Report", "qual_type", "none"),
        ("Individual Report", "status_reason_exited", "completed"),
        (
            "Progression Comment Report",
            "ds_provider",
            "Synthetic provider",
        ),
    ] {
        let row = ReportRow {
            id: Uuid::new_v4(),
            report: report.into(),
            version: 1,
            values: BTreeMap::from([(field.into(), value.into())]),
        };
        assert!(
            reporting::validate(&[row])
                .unwrap()
                .iter()
                .any(|s| s.contains("unresolved source definition"))
        );
    }
}
#[test]
fn actual_expenditure_uses_positive_bounded_decimal_cents() {
    for (value, expected) in [
        ("1", Some(100)),
        ("1.2", Some(120)),
        ("1.23", Some(123)),
        ("0.01", Some(1)),
        ("1.234", None),
        ("NaN", None),
        ("1e3", None),
        ("-1", None),
        ("0", None),
        ("999999999999999999999999", None),
    ] {
        assert_eq!(reporting::decimal_cents(value), expected);
    }
}
#[test]
fn ai_cannot_return_mutations_or_unattributed_content() {
    let c = case();
    let parse = |s| suggestions::parse(s, "We want a warm home", &c);
    assert!(parse(r#"{"suggestions":[{"kind":"approve","text":"yes","source_excerpt":"warm home","indicator":null,"goal_id":null,"amount_cents":null,"missing":[]}]}"#).is_err());
    assert!(parse(r#"{"suggestions":[{"kind":"goal","text":"Warm home","source_excerpt":"not in source","indicator":null,"goal_id":null,"amount_cents":null,"missing":[]}]}"#).is_err());
    assert!(parse(r#"{"suggestions":[{"kind":"goal","text":"Warm home","source_excerpt":"warm home","indicator":null,"goal_id":null,"amount_cents":null,"missing":["indicator"]}]}"#).is_ok());
}

//! The **roster engine** — pure, no I/O. Expands a resource's recurring [`RuleView`]s (minus dated
//! [`ExceptionView`]s) into concrete [`AvailabilityWindow`]s for a date, then reuses [`crate::slots`]
//! to find free times. Availability is **computed on demand**, never materialised (appointment-spec
//! §3/§4; rewrite-plan risk #3). [`common_free_slots`] intersects several resources so a booking that
//! needs, say, a provider *and* a room only offers times when **both** are free.

use time::{Date, OffsetDateTime};

use crate::slots::{self, AvailabilityWindow, Busy};

/// A recurring availability rule (the roster), as the engine sees it.
#[derive(Clone, Debug)]
pub struct RuleView {
    /// 0 = Monday … 6 = Sunday.
    pub weekday: u8,
    pub start_min: i32,
    pub end_min: i32,
    pub slot_minutes: i64,
    /// The session type this rule rosters (e.g. "standard", "acute"), carried onto its windows.
    pub session_type: Option<String>,
    pub valid_from: Date,
    pub valid_to: Option<Date>,
    /// Multi-week rotation: this rule applies when `week_index(date) % cycle_len == cycle_week`.
    pub cycle_len: i64,
    pub cycle_week: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionKind {
    /// Whole day off — the recurring roster does not apply.
    Off,
    /// Block an interval out of the day's windows (e.g. a meeting).
    Block,
    /// An extra window on top of the roster (e.g. an added clinic).
    Extra,
}

#[derive(Clone, Debug)]
pub struct ExceptionView {
    pub kind: ExceptionKind,
    pub start_min: Option<i32>,
    pub end_min: Option<i32>,
    pub slot_minutes: Option<i64>,
}

/// A fixed Monday epoch for anchoring multi-week cycles deterministically (1970-01-05 was a Monday).
fn cycle_epoch() -> Date {
    // Safe constant; `expect` is allowed in non-test only via fallback, so compute without panic.
    Date::from_ordinal_date(1970, 5).unwrap_or(Date::MIN)
}

/// Which week of the rotation `date` falls in (anchored at [`cycle_epoch`]).
fn week_index(date: Date) -> i64 {
    let days = (date - cycle_epoch()).whole_days();
    days.div_euclid(7)
}

/// The UTC instant for practice-local `date` at `min` minutes past midnight (DST-correct; handles
/// `min == 1440`, end of day). Roster minutes are the practice's wall clock — see [`crate::tz`].
fn at(date: Date, min: i32) -> OffsetDateTime {
    crate::tz::local_to_utc(date, min)
}

impl RuleView {
    fn applies_on(&self, date: Date) -> bool {
        if date.weekday().number_days_from_monday() != self.weekday {
            return false;
        }
        if date < self.valid_from {
            return false;
        }
        if let Some(to) = self.valid_to
            && date > to
        {
            return false;
        }
        week_index(date).rem_euclid(self.cycle_len.max(1)) == self.cycle_week
    }
}

/// Expand a resource's rules + exceptions into the bookable windows for `date`.
pub fn windows_on(
    rules: &[RuleView],
    exceptions: &[ExceptionView],
    date: Date,
) -> Vec<AvailabilityWindow> {
    // A whole-day off cancels the roster for the date.
    if exceptions.iter().any(|e| e.kind == ExceptionKind::Off) {
        // ...but explicit Extra windows can still add availability on a day off (e.g. a one-off clinic).
        return extras(exceptions, date);
    }

    let mut windows: Vec<AvailabilityWindow> = rules
        .iter()
        .filter(|r| r.applies_on(date))
        .map(|r| AvailabilityWindow {
            start: at(date, r.start_min),
            end: at(date, r.end_min),
            slot_minutes: r.slot_minutes,
            session_type: r.session_type.clone(),
        })
        .collect();

    windows.extend(extras(exceptions, date));

    // Subtract every Block interval from the windows.
    for e in exceptions.iter().filter(|e| e.kind == ExceptionKind::Block) {
        if let (Some(a), Some(b)) = (e.start_min, e.end_min) {
            let (bs, be) = (at(date, a), at(date, b));
            windows = windows
                .into_iter()
                .flat_map(|w| subtract(w, bs, be))
                .collect();
        }
    }
    windows.sort_by_key(|w| w.start);
    windows
}

fn extras(exceptions: &[ExceptionView], date: Date) -> Vec<AvailabilityWindow> {
    exceptions
        .iter()
        .filter(|e| e.kind == ExceptionKind::Extra)
        .filter_map(|e| match (e.start_min, e.end_min) {
            (Some(a), Some(b)) if b > a => Some(AvailabilityWindow {
                start: at(date, a),
                end: at(date, b),
                slot_minutes: e.slot_minutes.unwrap_or(15),
                session_type: None,
            }),
            _ => None,
        })
        .collect()
}

/// Remove `[bs, be)` from window `w`, yielding the 0–2 surviving pieces.
fn subtract(
    w: AvailabilityWindow,
    bs: OffsetDateTime,
    be: OffsetDateTime,
) -> Vec<AvailabilityWindow> {
    // No overlap → unchanged.
    if be <= w.start || bs >= w.end {
        return vec![w];
    }
    let mut out = Vec::new();
    if w.start < bs {
        out.push(AvailabilityWindow {
            start: w.start,
            end: bs,
            slot_minutes: w.slot_minutes,
            session_type: w.session_type.clone(),
        });
    }
    if be < w.end {
        out.push(AvailabilityWindow {
            start: be,
            end: w.end,
            slot_minutes: w.slot_minutes,
            session_type: w.session_type.clone(),
        });
    }
    out
}

/// One resource's computed availability for a search: its windows + what's already booked.
#[derive(Clone, Debug)]
pub struct ResourceAvail {
    pub windows: Vec<AvailabilityWindow>,
    pub busy: Vec<Busy>,
}

/// Free start times where **every** resource is simultaneously bookable for `duration_min` — the
/// multi-resource slot search (provider + room + …). Candidates come from the first resource's own
/// free slots, then are kept only if all the others are also free then.
pub fn common_free_slots(resources: &[ResourceAvail], duration_min: i64) -> Vec<OffsetDateTime> {
    let Some(first) = resources.first() else {
        return Vec::new();
    };
    slots::free_slots(&first.windows, &first.busy, duration_min)
        .into_iter()
        .filter(|&t| {
            resources
                .iter()
                .all(|r| slots::is_bookable(&r.windows, &r.busy, t, duration_min, false).is_ok())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn weekly(weekday: u8, start_min: i32, end_min: i32, slot: i64) -> RuleView {
        RuleView {
            weekday,
            start_min,
            end_min,
            slot_minutes: slot,
            session_type: None,
            valid_from: date!(2026 - 01 - 01),
            valid_to: None,
            cycle_len: 1,
            cycle_week: 0,
        }
    }

    #[test]
    fn expands_a_weekly_rule_on_the_matching_weekday_only() {
        // 2026-02-02 is a Monday (weekday 0); 2026-02-03 a Tuesday.
        let rules = [weekly(0, 540, 720, 15)]; // Mon 09:00–12:00
        let mon = windows_on(&rules, &[], date!(2026 - 02 - 02));
        assert_eq!(mon.len(), 1);
        assert_eq!(mon[0].start, super::at(date!(2026 - 02 - 02), 540));
        assert!(windows_on(&rules, &[], date!(2026 - 02 - 03)).is_empty());
    }

    #[test]
    fn day_off_cancels_the_roster() {
        let rules = [weekly(0, 540, 720, 15)];
        let off = [ExceptionView {
            kind: ExceptionKind::Off,
            start_min: None,
            end_min: None,
            slot_minutes: None,
        }];
        assert!(windows_on(&rules, &off, date!(2026 - 02 - 02)).is_empty());
    }

    #[test]
    fn block_splits_a_window_in_two() {
        let rules = [weekly(0, 540, 720, 15)]; // 09:00–12:00
        let block = [ExceptionView {
            kind: ExceptionKind::Block,
            start_min: Some(600), // 10:00
            end_min: Some(630),   // 10:30 (a meeting)
            slot_minutes: None,
        }];
        let w = windows_on(&rules, &block, date!(2026 - 02 - 02));
        assert_eq!(w.len(), 2, "09:00–10:00 and 10:30–12:00");
        assert_eq!(w[0].end, super::at(date!(2026 - 02 - 02), 600));
        assert_eq!(w[1].start, super::at(date!(2026 - 02 - 02), 630));
    }

    #[test]
    fn extra_window_adds_availability_even_on_a_day_off() {
        let off_plus_extra = [
            ExceptionView {
                kind: ExceptionKind::Off,
                start_min: None,
                end_min: None,
                slot_minutes: None,
            },
            ExceptionView {
                kind: ExceptionKind::Extra,
                start_min: Some(1020),
                end_min: Some(1080),
                slot_minutes: Some(20),
            },
        ];
        let w = windows_on(&[], &off_plus_extra, date!(2026 - 02 - 02));
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].slot_minutes, 20);
    }

    #[test]
    fn fortnightly_cycle_applies_on_alternate_weeks_only() {
        let mut r = weekly(0, 540, 600, 15);
        r.cycle_len = 2;
        r.cycle_week = super::week_index(date!(2026 - 02 - 02)).rem_euclid(2);
        assert!(!windows_on(&[r.clone()], &[], date!(2026 - 02 - 02)).is_empty());
        // The following Monday is the other week of the cycle → no availability.
        assert!(windows_on(&[r], &[], date!(2026 - 02 - 09)).is_empty());
    }

    #[test]
    fn common_free_slots_intersects_provider_and_room() {
        // Provider free 09:00–10:00; room busy 09:00–09:30 → only 09:30/09:45 work for a 15-min appt.
        let provider = ResourceAvail {
            windows: vec![AvailabilityWindow {
                start: super::at(date!(2026 - 02 - 02), 540),
                end: super::at(date!(2026 - 02 - 02), 600),
                slot_minutes: 15,
                session_type: None,
            }],
            busy: vec![],
        };
        let room = ResourceAvail {
            windows: provider.windows.clone(),
            busy: vec![Busy {
                start: super::at(date!(2026 - 02 - 02), 540),
                end: super::at(date!(2026 - 02 - 02), 570),
            }],
        };
        let slots = common_free_slots(&[provider, room], 15);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0], super::at(date!(2026 - 02 - 02), 570));
    }
}

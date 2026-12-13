//! Practice timezone — **Pacific/Auckland**, DST-correct.
//!
//! The board, the roster engine and day boundaries all speak the *practice's* wall clock, not UTC.
//! Times are still **stored as UTC instants** (what Postgres `timestamptz` holds); this module is the
//! single place that converts between a NZ wall-clock `(date, minute-of-day)` and the UTC instant it
//! denotes, and back. It bakes in the New Zealand DST rule rather than pulling a tz database, because
//! the practice timezone is one fixed, well-known zone — so this stays a pure, deterministic function
//! with no new dependency (and no `cargo deny`/`audit` surface).
//!
//! **NZ DST rule (since 2007):** NZDT (UTC+13) runs from **02:00 NZST on the last Sunday of September**
//! to **03:00 NZDT on the first Sunday of April**; NZST (UTC+12) otherwise. The one-hour "spring
//! forward" gap and "fall back" overlap are resolved deterministically (gap → NZDT, fold → NZST), which
//! is correct for every time except inside those two one-hour windows a year, where either answer is
//! defensible; appointments are not booked there in practice.

use time::{Date, Duration, Month, OffsetDateTime, Weekday};

/// The practice timezone identifier (also the IANA name the browser uses for display).
pub const PRACTICE_TZ: &str = "Pacific/Auckland";

const NZST_OFFSET_H: i64 = 12; // standard time, UTC+12
const NZDT_OFFSET_H: i64 = 13; // daylight time, UTC+13

/// The last `weekday` of `(year, month)`.
fn last_weekday(year: i32, month: Month, weekday: Weekday) -> Date {
    // Walk back from the last day of the month to the first matching weekday.
    let last_day = month.length(year);
    let mut d = Date::from_calendar_date(year, month, last_day).unwrap_or(Date::MIN);
    while d.weekday() != weekday {
        d = d.previous_day().unwrap_or(d);
    }
    d
}

/// The first `weekday` of `(year, month)`.
fn first_weekday(year: i32, month: Month, weekday: Weekday) -> Date {
    let mut d = Date::from_calendar_date(year, month, 1).unwrap_or(Date::MIN);
    while d.weekday() != weekday {
        d = d.next_day().unwrap_or(d);
    }
    d
}

/// Is the NZ wall-clock `(date, minute-of-day)` in daylight time (NZDT, UTC+13)?
fn is_nzdt(date: Date, min: i32) -> bool {
    match date.month() {
        // Peak of southern-hemisphere summer — always NZDT.
        Month::October | Month::November | Month::December | Month::January | Month::February => {
            true
        }
        // Deep winter — always NZST.
        Month::May | Month::June | Month::July | Month::August => false,
        // DST begins at 02:00 on the last Sunday of September.
        Month::September => {
            let start = last_weekday(date.year(), Month::September, Weekday::Sunday);
            match date.cmp(&start) {
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => min >= 120, // 02:00 NZST → 03:00 NZDT (02:00–02:59 is the gap)
            }
        }
        // DST ends at 03:00 NZDT on the first Sunday of April.
        Month::March => true,
        Month::April => {
            let end = first_weekday(date.year(), Month::April, Weekday::Sunday);
            match date.cmp(&end) {
                std::cmp::Ordering::Less => true,
                std::cmp::Ordering::Greater => false,
                std::cmp::Ordering::Equal => min < 180, // before 03:00 the fold is still NZDT
            }
        }
    }
}

/// The practice-timezone offset (in whole hours east of UTC) for a NZ wall-clock `(date, min)`.
fn offset_hours(date: Date, min: i32) -> i64 {
    if is_nzdt(date, min) {
        NZDT_OFFSET_H
    } else {
        NZST_OFFSET_H
    }
}

/// Convert a NZ wall-clock `(date, minute-of-day)` to the UTC instant it denotes. `min` may be `1440`
/// (end of day). This is the practice-TZ replacement for "UTC midnight + minutes".
pub fn local_to_utc(date: Date, min: i32) -> OffsetDateTime {
    let off = offset_hours(date, min);
    date.midnight().assume_utc() + Duration::minutes(i64::from(min)) - Duration::hours(off)
}

/// The UTC instants bounding the practice-local calendar `date`: `[local 00:00, next-day local 00:00)`.
/// A DST day is 23 or 25 hours long; anchoring both ends on local midnight keeps that correct.
pub fn day_bounds(date: Date) -> (OffsetDateTime, OffsetDateTime) {
    let start = local_to_utc(date, 0);
    let end = date
        .next_day()
        .map(|d| local_to_utc(d, 0))
        .unwrap_or(start + Duration::days(1));
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn nzst_in_winter_is_utc_plus_12() {
        // 1 July 2026, 09:00 NZST → 1 July 2026 21:00 UTC previous... i.e. 09:00 - 12h = 21:00 prev day.
        assert_eq!(
            local_to_utc(date!(2026 - 07 - 01), 540),
            datetime!(2026-06-30 21:00 UTC)
        );
    }

    #[test]
    fn nzdt_in_summer_is_utc_plus_13() {
        // 1 Jan 2026, 09:00 NZDT → 09:00 - 13h = 20:00 the previous day UTC.
        assert_eq!(
            local_to_utc(date!(2026 - 01 - 01), 540),
            datetime!(2025-12-31 20:00 UTC)
        );
    }

    #[test]
    fn dst_starts_last_sunday_of_september() {
        // 2026: last Sunday of September is the 27th. 01:59 is still NZST (+12); 03:00 is NZDT (+13).
        let start = last_weekday(2026, Month::September, Weekday::Sunday);
        assert_eq!(start, date!(2026 - 09 - 27));
        assert!(!is_nzdt(start, 119)); // 01:59
        assert!(is_nzdt(start, 180)); // 03:00
    }

    #[test]
    fn dst_ends_first_sunday_of_april() {
        // 2026: first Sunday of April is the 5th. 02:59 is still NZDT (+13); 03:00 is NZST (+12).
        let end = first_weekday(2026, Month::April, Weekday::Sunday);
        assert_eq!(end, date!(2026 - 04 - 05));
        assert!(is_nzdt(end, 179)); // 02:59
        assert!(!is_nzdt(end, 180)); // 03:00
    }

    #[test]
    fn day_bounds_span_a_whole_local_day() {
        // A winter day (NZST): local midnight 2026-07-01 == 2026-06-30 12:00 UTC, 24h long.
        let (from, to) = day_bounds(date!(2026 - 07 - 01));
        assert_eq!(from, datetime!(2026-06-30 12:00 UTC));
        assert_eq!(to, datetime!(2026-07-01 12:00 UTC));
        assert_eq!((to - from), Duration::hours(24));
    }

    #[test]
    fn spring_forward_day_is_23_hours() {
        // The day DST starts (27 Sep 2026) loses an hour → 23h long.
        let (from, to) = day_bounds(date!(2026 - 09 - 27));
        assert_eq!((to - from), Duration::hours(23));
    }

    #[test]
    fn fall_back_day_is_25_hours() {
        // The day DST ends (5 Apr 2026) gains an hour → 25h long.
        let (from, to) = day_bounds(date!(2026 - 04 - 05));
        assert_eq!((to - from), Duration::hours(25));
    }
}

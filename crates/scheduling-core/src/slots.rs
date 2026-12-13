//! The slot engine — **computed**, not materialised. The legacy wrote one `AppLine` row per empty
//! slot and regenerated them on every edit, with double-booking faked by incrementing `WhenAppoint`
//! seconds (appointment-spec §3/§4). Spec §10 says redesign, not transliterate: here a bookable slot
//! is *derived* from a provider's availability windows minus their existing bookings, so nothing has
//! to be regenerated and there is no seconds-stacking sentinel. Pure and unit-tested.

use time::{Duration, OffsetDateTime};

/// A window of time a provider is available, divided into `slot_minutes` steps.
#[derive(Clone, Debug)]
pub struct AvailabilityWindow {
    pub start: OffsetDateTime,
    pub end: OffsetDateTime,
    pub slot_minutes: i64,
    /// The session type this window rosters (e.g. "standard", "acute", "telehealth"), if the rule set
    /// one — surfaced on the board and on computed slots so a booking can match an encounter class.
    pub session_type: Option<String>,
}

/// An existing (non-cancelled) booking that occupies `[start, end)`.
#[derive(Clone, Copy, Debug)]
pub struct Busy {
    pub start: OffsetDateTime,
    pub end: OffsetDateTime,
}

impl Busy {
    fn overlaps(&self, start: OffsetDateTime, end: OffsetDateTime) -> bool {
        // Half-open intervals overlap iff start < other.end && other.start < end (spec §4).
        start < self.end && self.start < end
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookingError {
    /// The requested time isn't fully inside any availability window.
    OutsideAvailability,
    /// The requested time overlaps an existing booking (and double-booking wasn't permitted).
    Overlaps,
    /// Duration must be positive.
    BadDuration,
}

/// Free slot start times for a requested `duration_min`, in chronological order: every step in a
/// window where the whole `[start, start+duration)` fits the window and overlaps no busy interval.
pub fn free_slots(
    windows: &[AvailabilityWindow],
    busy: &[Busy],
    duration_min: i64,
) -> Vec<OffsetDateTime> {
    let mut out = Vec::new();
    if duration_min <= 0 {
        return out;
    }
    let dur = Duration::minutes(duration_min);
    for w in windows {
        if w.slot_minutes <= 0 {
            continue;
        }
        let step = Duration::minutes(w.slot_minutes);
        let mut t = w.start;
        while t + dur <= w.end {
            let end = t + dur;
            if !busy.iter().any(|b| b.overlaps(t, end)) {
                out.push(t);
            }
            t += step;
        }
    }
    out.sort();
    out
}

/// Can an appointment of `duration_min` be booked at `start`? It must fit entirely within some
/// availability window and (unless `allow_double`) overlap no existing booking.
pub fn is_bookable(
    windows: &[AvailabilityWindow],
    busy: &[Busy],
    start: OffsetDateTime,
    duration_min: i64,
    allow_double: bool,
) -> Result<(), BookingError> {
    if duration_min <= 0 {
        return Err(BookingError::BadDuration);
    }
    let end = start + Duration::minutes(duration_min);
    let in_window = windows.iter().any(|w| start >= w.start && end <= w.end);
    if !in_window {
        return Err(BookingError::OutsideAvailability);
    }
    if !allow_double && busy.iter().any(|b| b.overlaps(start, end)) {
        return Err(BookingError::Overlaps);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn win() -> AvailabilityWindow {
        AvailabilityWindow {
            start: datetime!(2026-02-02 09:00 UTC),
            end: datetime!(2026-02-02 10:00 UTC),
            slot_minutes: 15,
            session_type: None,
        }
    }

    #[test]
    fn free_slots_step_and_fit() {
        // 09:00–10:00, 15-min steps, 15-min appts, nothing booked → 09:00,09:15,09:30,09:45.
        let s = free_slots(&[win()], &[], 15);
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], datetime!(2026-02-02 09:00 UTC));
        assert_eq!(s[3], datetime!(2026-02-02 09:45 UTC));
    }

    #[test]
    fn free_slots_excludes_busy_and_respects_duration() {
        let busy = [Busy {
            start: datetime!(2026-02-02 09:15 UTC),
            end: datetime!(2026-02-02 09:30 UTC),
        }];
        // 30-min appts, 15-min steps: 09:00 → [09:00,09:30) overlaps busy; 09:15 → overlaps;
        // 09:30 → [09:30,10:00) clear; 09:45 → ends 10:15 > window. So only 09:30 is free.
        let s = free_slots(&[win()], &busy, 30);
        assert_eq!(s, vec![datetime!(2026-02-02 09:30 UTC)]);
    }

    #[test]
    fn is_bookable_checks_window_and_overlap() {
        let busy = [Busy {
            start: datetime!(2026-02-02 09:00 UTC),
            end: datetime!(2026-02-02 09:15 UTC),
        }];
        // Overlaps the 09:00 booking.
        assert_eq!(
            is_bookable(&[win()], &busy, datetime!(2026-02-02 09:05 UTC), 15, false),
            Err(BookingError::Overlaps)
        );
        // Double-booking explicitly allowed (spec §4: intentional, but a flag not a seconds hack).
        assert!(is_bookable(&[win()], &busy, datetime!(2026-02-02 09:05 UTC), 15, true).is_ok());
        // Outside the window (runs past 10:00).
        assert_eq!(
            is_bookable(&[win()], &[], datetime!(2026-02-02 09:50 UTC), 15, false),
            Err(BookingError::OutsideAvailability)
        );
        // A clean free slot.
        assert!(is_bookable(&[win()], &busy, datetime!(2026-02-02 09:30 UTC), 15, false).is_ok());
    }
}

//! The clinical-urgency **floor** — the system-owned safety layer, deliberately **not** practice-
//! authored. It mirrors `clinical-safety`'s hard-block idea: certain presenting codes are red flags
//! that force a minimum [`UrgencyBand`] no practice rule can lower (the [`crate::engine::evaluate`]
//! starting band). Practices tune *within* the floor; they never set it.
//!
//! The red-flag code → band mapping is reference data (seeded/versioned, owned centrally and subject
//! to clinical governance), injected as a [`RedFlagSet`] so this module stays pure and testable. The
//! sets below are illustrative placeholders for the skeleton — real red-flag terminology is TODO and
//! must be clinically signed off before go-live (cf. `clinical-safety`'s "differential-test before
//! go-live" discipline).

use crate::engine::{RequestFacts, UrgencyBand};
use std::collections::HashMap;

/// The injected red-flag reference data: presenting code → the minimum band it forces.
#[derive(Clone, Debug, Default)]
pub struct RedFlagSet {
    by_code: HashMap<String, UrgencyBand>,
}

impl RedFlagSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a presenting code as forcing at least `band`.
    pub fn with(mut self, code: &str, band: UrgencyBand) -> Self {
        self.by_code.insert(code.to_string(), band);
        self
    }

    /// The highest band any of the request's presenting codes forces, or `Routine` if none.
    fn forced_band(&self, facts: &RequestFacts) -> UrgencyBand {
        facts
            .presenting_codes
            .iter()
            .filter_map(|c| self.by_code.get(c).copied())
            .max()
            .unwrap_or(UrgencyBand::Routine)
    }
}

/// Compute the system-owned clinical-urgency floor for a request. This is the band passed to
/// [`crate::engine::evaluate`]; practice rules can only move the final band at or above it.
pub fn clinical_floor(red_flags: &RedFlagSet, facts: &RequestFacts) -> UrgencyBand {
    red_flags.forced_band(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red_flags() -> RedFlagSet {
        // Illustrative only — NOT a clinically validated set.
        RedFlagSet::new()
            .with("CHEST-PAIN", UrgencyBand::Emergency)
            .with("STROKE-SX", UrgencyBand::Emergency)
            .with("FEVER-INFANT", UrgencyBand::SameDay)
    }

    fn facts_with(codes: &[&str]) -> RequestFacts {
        RequestFacts {
            presenting_codes: codes.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn no_red_flag_is_routine() {
        assert_eq!(
            clinical_floor(&red_flags(), &facts_with(&["SORE-THROAT"])),
            UrgencyBand::Routine
        );
    }

    #[test]
    fn red_flag_forces_emergency() {
        assert_eq!(
            clinical_floor(&red_flags(), &facts_with(&["CHEST-PAIN"])),
            UrgencyBand::Emergency
        );
    }

    #[test]
    fn highest_band_wins_across_codes() {
        assert_eq!(
            clinical_floor(&red_flags(), &facts_with(&["FEVER-INFANT", "CHEST-PAIN"])),
            UrgencyBand::Emergency
        );
    }
}

//! # subsidy — the single shared Subsidy/GMS/Capitation engine
//!
//! Subsidy/GMS derivation that legacy primary-care systems typically copy across their patient
//! register, clinical, accounts and PHO-export modules. This crate is that logic **once** — pure (no
//! I/O, no DB, no clock), so it is exhaustively testable and can be differential-tested against a
//! reference dataset.
//!
//! ## Phase 0 scope — funding *category* resolution only
//!
//! Phase 0 implements the reusable rule: resolving a patient's **funding category** from their
//! attributes at the date of service. It deliberately does **not** hard-code dollar subsidy rates or
//! statutory age thresholds — those are **reference data** that must be seeded and versioned, and
//! validated with test vectors before production use. Thresholds are therefore injected via
//! [`SubsidyRules`], never baked in as fact.
//!
//! ⚠️ The precedence encoded in [`resolve_category`] is **provisional**, derived from
//! patient-register/PHO specs; the tests below are *characterization* tests that lock current
//! behaviour, not an assertion of statutory correctness. Validate against a reference dataset before
//! relying on it.

use serde::{Deserialize, Serialize};

/// What determines a patient's funding category at the moment of service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FundingInputs {
    /// Patient's age in completed years at the date of service.
    pub age_years: u32,
    /// Holds a current Community Services Card.
    pub holds_csc: bool,
    /// Holds a current High Use Health Card.
    pub holds_huhc: bool,
    /// Enrolled (capitated) at this practice vs a casual/CSC-only visit.
    pub enrolled: bool,
}

/// Injected reference data: the thresholds that distinguish age bands. Seeded/versioned from the DB,
/// **not** compile-time constants — statutory values change (the child zero-fee age has moved 6→13→14)
/// and differ by funding programme.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SubsidyRules {
    /// Patients aged at or below this get the [`FundingCategory::Child`] category.
    pub child_max_age_inclusive: u32,
    /// Patients above the child age and at or below this get [`FundingCategory::Youth`].
    pub youth_max_age_inclusive: u32,
}

/// The resolved funding category. The money rate for each is a separate reference-data lookup (later
/// phase); this is purely the classification the legacy duplicated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FundingCategory {
    /// High User Health Card — highest-concession path.
    Huhc,
    /// Community Services Card concession.
    Csc,
    /// Child band (age ≤ `child_max_age_inclusive`).
    Child,
    /// Youth band (child age < age ≤ `youth_max_age_inclusive`).
    Youth,
    /// Standard adult rate.
    Standard,
}

/// Resolve a patient's funding category. Precedence (provisional — validate vs a reference dataset):
/// HUHC → CSC → Child → Youth → Standard. HUHC/CSC outrank age bands because the concession applies
/// regardless of age; this mirrors the legacy's card-first checks.
pub fn resolve_category(inputs: &FundingInputs, rules: &SubsidyRules) -> FundingCategory {
    if inputs.holds_huhc {
        FundingCategory::Huhc
    } else if inputs.holds_csc {
        FundingCategory::Csc
    } else if inputs.age_years <= rules.child_max_age_inclusive {
        FundingCategory::Child
    } else if inputs.age_years <= rules.youth_max_age_inclusive {
        FundingCategory::Youth
    } else {
        FundingCategory::Standard
    }
}

/// GMS (General Medical Services) subsidy category code, ported from `patientregister-spec.md` §4
/// (`CommonFunctions.CalcGMS`, the cleaner of the two legacy implementations — the other,
/// `GetCurrectGMS`, had a 15–18 gap returning `'\0'`, spec §10.2). Codes are single chars as the
/// legacy stores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GmsCategory {
    /// `N` — non-resident (no GMS entitlement).
    NonResident,
    /// `Y` — youngest band (age < 6).
    Under6,
    /// `C` — child, only when the `GMSUnder13` practice toggle is on (age < 14).
    Child,
    /// `J` — juvenile (age < 18).
    Juvenile,
    /// `A` — adult (default).
    Adult,
}

impl GmsCategory {
    /// The single-character code the legacy persisted (`FundingStatus`/`GMSCode` style).
    pub fn code(self) -> char {
        match self {
            GmsCategory::NonResident => 'N',
            GmsCategory::Under6 => 'Y',
            GmsCategory::Child => 'C',
            GmsCategory::Juvenile => 'J',
            GmsCategory::Adult => 'A',
        }
    }
}

/// NZ residency status, ported from the spec §4 lookup (`1 = Non NZ, 2 = NZ, 3 = Eligible Non NZ`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Residency {
    NonResident,
    NewZealand,
    EligibleNonResident,
}

/// Resolve the GMS category. Mirrors `CalcGMS` (spec §4): non-resident → `N`; else by age bands,
/// with the `gms_under_13` practice toggle inserting the `C` (child) band. This closes the legacy's
/// 15–18 gap by making the juvenile band cover everything up to 18.
pub fn resolve_gms(age_years: u32, residency: Residency, gms_under_13: bool) -> GmsCategory {
    if residency == Residency::NonResident {
        return GmsCategory::NonResident;
    }
    if age_years < 6 {
        GmsCategory::Under6
    } else if gms_under_13 && age_years < 14 {
        GmsCategory::Child
    } else if age_years < 18 {
        GmsCategory::Juvenile
    } else {
        GmsCategory::Adult
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test fixture ONLY — not authoritative statutory values. See the module-level warning.
    const FIXTURE_RULES: SubsidyRules = SubsidyRules {
        child_max_age_inclusive: 13,
        youth_max_age_inclusive: 24,
    };

    #[test]
    fn gms_non_resident_overrides_age() {
        assert_eq!(
            resolve_gms(3, Residency::NonResident, true),
            GmsCategory::NonResident
        );
    }

    #[test]
    fn gms_age_bands_with_under13_toggle() {
        assert_eq!(
            resolve_gms(5, Residency::NewZealand, true),
            GmsCategory::Under6
        );
        assert_eq!(
            resolve_gms(6, Residency::NewZealand, true),
            GmsCategory::Child
        );
        assert_eq!(
            resolve_gms(13, Residency::NewZealand, true),
            GmsCategory::Child
        );
        assert_eq!(
            resolve_gms(14, Residency::NewZealand, true),
            GmsCategory::Juvenile
        );
        // The legacy 15–18 gap is closed: 17 is Juvenile, not '\0'.
        assert_eq!(
            resolve_gms(17, Residency::NewZealand, true),
            GmsCategory::Juvenile
        );
        assert_eq!(
            resolve_gms(18, Residency::NewZealand, true),
            GmsCategory::Adult
        );
    }

    #[test]
    fn gms_without_under13_toggle_skips_child_band() {
        // Without the toggle, 6..18 is all Juvenile.
        assert_eq!(
            resolve_gms(6, Residency::NewZealand, false),
            GmsCategory::Juvenile
        );
        assert_eq!(
            resolve_gms(13, Residency::NewZealand, false),
            GmsCategory::Juvenile
        );
    }

    fn inputs(age: u32, csc: bool, huhc: bool) -> FundingInputs {
        FundingInputs {
            age_years: age,
            holds_csc: csc,
            holds_huhc: huhc,
            enrolled: true,
        }
    }

    #[test]
    fn huhc_outranks_everything() {
        assert_eq!(
            resolve_category(&inputs(8, true, true), &FIXTURE_RULES),
            FundingCategory::Huhc
        );
    }

    #[test]
    fn csc_outranks_age_bands() {
        assert_eq!(
            resolve_category(&inputs(10, true, false), &FIXTURE_RULES),
            FundingCategory::Csc
        );
    }

    #[test]
    fn child_youth_standard_boundaries() {
        assert_eq!(
            resolve_category(&inputs(13, false, false), &FIXTURE_RULES),
            FundingCategory::Child
        );
        assert_eq!(
            resolve_category(&inputs(14, false, false), &FIXTURE_RULES),
            FundingCategory::Youth
        );
        assert_eq!(
            resolve_category(&inputs(24, false, false), &FIXTURE_RULES),
            FundingCategory::Youth
        );
        assert_eq!(
            resolve_category(&inputs(25, false, false), &FIXTURE_RULES),
            FundingCategory::Standard
        );
    }
}

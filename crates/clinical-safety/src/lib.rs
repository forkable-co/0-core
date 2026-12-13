//! # clinical-safety — prescribing safety engine
//!
//! Ported from a prescribing-safety specification (§5, the safety-critical rules). Pure (no I/O, no
//! clock): the caller supplies the candidate warnings (from a drug-data provider, e.g. NZF/MIMS) and
//! the patient context; this engine decides **block vs warn**, applies suppression, and orders the
//! warnings for display. Patient-safety-critical → **ported exactly, exhaustively tested** (incl.
//! property tests). The one true hard block is a Severity-3 drug-drug/substance interaction.
//!
//! ⚠️ These are ported from decompiled legacy rules; before any production use they must be
//! **differential-tested against the legacy
//! `ValidateSevereMedicalWarnForNZF`/`CheckRegStatus`/`ValidatePregnancySuppress` output**. The
//! `CheckRegStatus` bit semantics in particular (the spec notes a "reverse the binary string" step)
//! need confirmation against real data.

use serde::{Deserialize, Serialize};

/// Warning severity. Text per spec §5: `0=None,1=Mild,2=Moderate,3=Severe`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    None = 0,
    Mild = 1,
    Moderate = 2,
    Severe = 3,
}

/// The warning "Type" (spec §5). Drives both the hard-block rule (I/O at Severity 3) and the display
/// sort rank (I=100, P=200, G/A/S/O=300, U=400).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WarnType {
    /// `I` — drug-drug interaction.
    Interaction,
    /// `O` — substance/allergy.
    Substance,
    /// `P` — pregnancy.
    Pregnancy,
    /// `G` — general.
    General,
    /// `A` — allergy class.
    AllergyClass,
    /// `S` — special.
    Special,
    /// `U` — unknown/other.
    Unknown,
}

impl WarnType {
    /// Display rank (spec §5): lower sorts first. I=100, P=200, G/A/S/O=300, U=400.
    pub fn rank(self) -> u32 {
        match self {
            WarnType::Interaction => 100,
            WarnType::Pregnancy => 200,
            WarnType::General
            | WarnType::AllergyClass
            | WarnType::Special
            | WarnType::Substance => 300,
            WarnType::Unknown => 400,
        }
    }

    /// The two types that can constitute the Severity-3 hard block (spec §5): `I` and `O`.
    fn is_hard_blockable(self) -> bool {
        matches!(self, WarnType::Interaction | WarnType::Substance)
    }
}

/// Drug-drug action code (spec §5): `0=Avoid,1=Adjust,2=Monitor,3=Information,4=No Action`. `Avoid`
/// sorts first alongside Severity-3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Avoid = 0,
    Adjust = 1,
    Monitor = 2,
    Information = 3,
    NoAction = 4,
}

/// One candidate warning for a proposed prescription, as produced by the drug-data provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedicationWarning {
    pub severity: Severity,
    pub warn_type: WarnType,
    pub action: Action,
    pub message: String,
}

/// Patient/staff context that modulates screening (spec §5).
#[derive(Clone, Copy, Debug)]
pub struct ScreenContext {
    /// `Medication.SuppressInteract != 0` — bypasses interaction checking entirely (preserve + audit).
    pub suppress_interact: bool,
    /// `StaffDetails.MildMedWarnPrompt == 1` — Mild warnings are shown only when this is set.
    pub mild_med_warn_prompt: bool,
    /// Whether the patient is within the configured child-bearing window for their assigned sex.
    /// When false, Type `P` (pregnancy) warnings are suppressed (spec §5 `ValidatePregnancySuppress`).
    pub in_childbearing_window: bool,
}

/// The outcome of screening a proposed prescription.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScreenResult {
    /// True if the save must be refused (the Severity-3 I/O hard block). The only true hard block.
    pub blocked: bool,
    /// Human-readable reason when blocked.
    pub block_reason: Option<String>,
    /// Warnings to display, suppression-filtered and sorted (Avoid/Severe first, then by rank).
    pub warnings: Vec<MedicationWarning>,
    /// Set when `suppress_interact` short-circuited screening — the caller must audit this.
    pub suppressed: bool,
}

/// Screen a proposed prescription's candidate warnings. Mirrors `ValidateSevereMedicalWarnForNZF`
/// (spec §5): Severity-3 I/O → hard block; Moderate → always warn; Mild → warn only if the staff
/// prompt is on; pregnancy warnings suppressed outside the child-bearing window; `suppress_interact`
/// bypasses everything.
pub fn screen(candidates: &[MedicationWarning], ctx: ScreenContext) -> ScreenResult {
    // SuppressInteract bypasses interaction checking entirely (spec §5 :2057). Audited by the caller.
    if ctx.suppress_interact {
        return ScreenResult {
            blocked: false,
            block_reason: None,
            warnings: Vec::new(),
            suppressed: true,
        };
    }

    // Pregnancy suppression: drop Type P warnings when outside the child-bearing window.
    let mut kept: Vec<MedicationWarning> = candidates
        .iter()
        .filter(|w| !(w.warn_type == WarnType::Pregnancy && !ctx.in_childbearing_window))
        .cloned()
        .collect();

    // Hard block: a Severe (3) drug-drug (I) or substance (O) warning refuses the save.
    let blocker = kept
        .iter()
        .find(|w| w.severity == Severity::Severe && w.warn_type.is_hard_blockable());
    let (blocked, block_reason) = match blocker {
        Some(w) => (
            true,
            Some(format!("severe {:?}: {}", w.warn_type, w.message)),
        ),
        None => (false, None),
    };

    // Mild warnings are shown only when the staff prompt is enabled (Moderate/Severe always shown).
    kept.retain(|w| w.severity != Severity::Mild || ctx.mild_med_warn_prompt);

    // Sort: Avoid action or Severe severity first, then by display rank.
    kept.sort_by(|a, b| {
        let key = |w: &MedicationWarning| {
            let priority = u8::from(!(w.action == Action::Avoid || w.severity == Severity::Severe));
            (priority, w.warn_type.rank())
        };
        key(a).cmp(&key(b))
    });

    ScreenResult {
        blocked,
        block_reason,
        warnings: kept,
        suppressed: false,
    }
}

/// Patient registration status (spec §4 / §5 bitmask). Each maps to a bit index in the drug's
/// restriction mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegStatus {
    Casual = 0,
    Registered = 1,
    Deceased = 2,
    Transferred = 3,
    Visitor = 4,
    NotRegistered = 5,
    Other = 6,
}

/// Restricted/controlled-drug check (spec §5 `CheckRegStatus`). `restriction_mask` has one bit per
/// [`RegStatus`]; if the bit for the patient's current registration status is set, the drug is
/// **blocked** for that patient.
///
/// ⚠️ The legacy builds this mask by stringifying to binary and reversing it; this implements the
/// resulting semantic (bit at the status index). Confirm against real data before go-live.
pub fn check_reg_status_blocked(restriction_mask: u8, patient: RegStatus) -> bool {
    let index = patient as u8;
    (restriction_mask >> index) & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warn(severity: Severity, warn_type: WarnType, action: Action) -> MedicationWarning {
        MedicationWarning {
            severity,
            warn_type,
            action,
            message: format!("{warn_type:?}/{severity:?}"),
        }
    }

    fn ctx() -> ScreenContext {
        ScreenContext {
            suppress_interact: false,
            mild_med_warn_prompt: true,
            in_childbearing_window: true,
        }
    }

    #[test]
    fn severe_interaction_hard_blocks() {
        let r = screen(
            &[warn(Severity::Severe, WarnType::Interaction, Action::Avoid)],
            ctx(),
        );
        assert!(r.blocked);
        assert!(r.block_reason.is_some());
    }

    #[test]
    fn severe_substance_hard_blocks() {
        let r = screen(
            &[warn(Severity::Severe, WarnType::Substance, Action::Avoid)],
            ctx(),
        );
        assert!(r.blocked);
    }

    #[test]
    fn severe_pregnancy_does_not_hard_block() {
        // Only I and O hard-block; a Severe pregnancy warning warns but does not block.
        let r = screen(
            &[warn(Severity::Severe, WarnType::Pregnancy, Action::Avoid)],
            ctx(),
        );
        assert!(!r.blocked);
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn moderate_warns_but_does_not_block() {
        let r = screen(
            &[warn(
                Severity::Moderate,
                WarnType::Interaction,
                Action::Monitor,
            )],
            ctx(),
        );
        assert!(!r.blocked);
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn mild_hidden_without_prompt() {
        let mut c = ctx();
        c.mild_med_warn_prompt = false;
        let r = screen(
            &[warn(
                Severity::Mild,
                WarnType::Interaction,
                Action::Information,
            )],
            c,
        );
        assert!(r.warnings.is_empty());
        // With the prompt on, it is shown.
        let r2 = screen(
            &[warn(
                Severity::Mild,
                WarnType::Interaction,
                Action::Information,
            )],
            ctx(),
        );
        assert_eq!(r2.warnings.len(), 1);
    }

    #[test]
    fn suppress_interact_bypasses_everything() {
        let mut c = ctx();
        c.suppress_interact = true;
        // Even a severe interaction is bypassed (but flagged suppressed for audit).
        let r = screen(
            &[warn(Severity::Severe, WarnType::Interaction, Action::Avoid)],
            c,
        );
        assert!(!r.blocked);
        assert!(r.suppressed);
        assert!(r.warnings.is_empty());
    }

    #[test]
    fn pregnancy_suppressed_outside_window() {
        let mut c = ctx();
        c.in_childbearing_window = false;
        let r = screen(
            &[warn(
                Severity::Moderate,
                WarnType::Pregnancy,
                Action::Information,
            )],
            c,
        );
        assert!(r.warnings.is_empty());
        // Inside the window it is kept.
        let r2 = screen(
            &[warn(
                Severity::Moderate,
                WarnType::Pregnancy,
                Action::Information,
            )],
            ctx(),
        );
        assert_eq!(r2.warnings.len(), 1);
    }

    #[test]
    fn sort_puts_avoid_and_severe_first_then_rank() {
        let candidates = vec![
            warn(Severity::Moderate, WarnType::Unknown, Action::Monitor), // low priority, rank 400
            warn(Severity::Severe, WarnType::Substance, Action::Monitor), // severe → first (but blocks)
            warn(Severity::Moderate, WarnType::Interaction, Action::Avoid), // avoid → first, rank 100
        ];
        let r = screen(&candidates, ctx());
        // First must be an Avoid-or-Severe entry; the Unknown/Monitor one is last.
        assert_eq!(r.warnings.last().unwrap().warn_type, WarnType::Unknown);
        assert!(
            r.warnings[0].action == Action::Avoid || r.warnings[0].severity == Severity::Severe
        );
    }

    #[test]
    fn reg_status_bitmask() {
        // Mask with the Registered bit (index 1) set → a Registered patient is blocked.
        let mask = 1 << (RegStatus::Registered as u8);
        assert!(check_reg_status_blocked(mask, RegStatus::Registered));
        assert!(!check_reg_status_blocked(mask, RegStatus::Casual));
    }

    proptest::proptest! {
        /// A Severe I/O warning always blocks (unless suppressed); nothing else does.
        #[test]
        fn severe_io_is_the_only_block(
            sev in 0u8..=3,
            wt in 0u8..=6,
        ) {
            let severity = [Severity::None, Severity::Mild, Severity::Moderate, Severity::Severe][sev as usize];
            let warn_type = [
                WarnType::Interaction, WarnType::Substance, WarnType::Pregnancy, WarnType::General,
                WarnType::AllergyClass, WarnType::Special, WarnType::Unknown,
            ][wt as usize];
            let r = screen(&[warn(severity, warn_type, Action::Monitor)], ctx());
            let should_block = severity == Severity::Severe
                && matches!(warn_type, WarnType::Interaction | WarnType::Substance);
            proptest::prop_assert_eq!(r.blocked, should_block);
        }
    }
}

//! NZ Level-1 ethnicity grouping, for **equity monitoring only** (the simulate backtest's ethnicity
//! bucket). Two governance rules are load-bearing here, aligned with Māori data sovereignty:
//!
//! 1. **Ethnicity never drives prioritisation.** It is deliberately *not* a field on
//!    [`crate::engine::RequestFacts`], so the engine cannot see it and a rule cannot key priority off it.
//!    It enters only the simulate *report* (to reveal whether a rule change widens or narrows an
//!    inequity), never the decision.
//! 2. **Small cells are suppressed** in the report ([`crate::simulate`]), so a change affecting a handful
//!    of people in a group can't re-identify them.
//!
//! Grouping uses the NZ Standard Classification of Ethnicity: the leading digit of a code is its Level-1
//! group, and the standard **output prioritisation** (Māori → Pacific → Asian → MELAA → Other →
//! European → Residual) collapses a person's multiple ethnicities to the single group they are counted
//! as for monitoring.

/// NZ Standard Classification of Ethnicity, Level 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EthnicityGroup {
    Maori,
    Pacific,
    Asian,
    /// Middle Eastern / Latin American / African.
    Melaa,
    Other,
    European,
    /// Residual categories (not stated / refused / don't know / outside scope).
    Residual,
}

impl EthnicityGroup {
    /// The Level-1 group from a NZ ethnicity code (the leading digit is the Level-1 class). `None` for an
    /// unrecognised code (e.g. a SNOMED concept that isn't a numeric classification code).
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().chars().next()? {
            '1' => Some(Self::European),
            '2' => Some(Self::Maori),
            '3' => Some(Self::Pacific),
            '4' => Some(Self::Asian),
            '5' => Some(Self::Melaa),
            '6' => Some(Self::Other),
            '9' => Some(Self::Residual),
            _ => None,
        }
    }

    /// Output-prioritisation rank (lower = counted first): Māori, then Pacific, Asian, MELAA, Other,
    /// European, Residual (MoH HISO 10001).
    fn rank(self) -> u8 {
        match self {
            Self::Maori => 0,
            Self::Pacific => 1,
            Self::Asian => 2,
            Self::Melaa => 3,
            Self::Other => 4,
            Self::European => 5,
            Self::Residual => 6,
        }
    }

    /// The single group a person with these (possibly multiple) ethnicities is counted as, by the
    /// standard output prioritisation. `None` if `groups` is empty.
    pub fn prioritise(groups: &[EthnicityGroup]) -> Option<EthnicityGroup> {
        groups.iter().copied().min_by_key(|g| g.rank())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Maori => "maori",
            Self::Pacific => "pacific",
            Self::Asian => "asian",
            Self::Melaa => "melaa",
            Self::Other => "other",
            Self::European => "european",
            Self::Residual => "residual",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level1_from_leading_digit() {
        assert_eq!(
            EthnicityGroup::from_code("21111"),
            Some(EthnicityGroup::Maori)
        ); // NZ Māori
        assert_eq!(
            EthnicityGroup::from_code("10000"),
            Some(EthnicityGroup::European)
        );
        assert_eq!(
            EthnicityGroup::from_code("37"),
            Some(EthnicityGroup::Pacific)
        );
        assert_eq!(
            EthnicityGroup::from_code("94444"),
            Some(EthnicityGroup::Residual)
        );
        assert_eq!(EthnicityGroup::from_code("snomed:x"), None);
        assert_eq!(EthnicityGroup::from_code(""), None);
    }

    #[test]
    fn prioritise_counts_maori_first() {
        // A person recorded as European + Māori is counted as Māori.
        assert_eq!(
            EthnicityGroup::prioritise(&[EthnicityGroup::European, EthnicityGroup::Maori]),
            Some(EthnicityGroup::Maori)
        );
        // Pacific outranks Asian/European.
        assert_eq!(
            EthnicityGroup::prioritise(&[
                EthnicityGroup::Asian,
                EthnicityGroup::Pacific,
                EthnicityGroup::European
            ]),
            Some(EthnicityGroup::Pacific)
        );
        assert_eq!(EthnicityGroup::prioritise(&[]), None);
    }
}

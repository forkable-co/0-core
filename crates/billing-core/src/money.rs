//! Money maths — exact decimal, no floats (accounts-spec §2/§4). Amounts are **GST-inclusive**; GST is
//! **derived, never stored**, at the date-driven rate. Rounding is **per line, 2 dp, before
//! summation** (the legacy's `ToString("#00.00")` order) — replicate that, not a single total-level
//! round, to match cents.
//!
//! ⚠️ Rounding strategy is midpoint-away-from-zero; confirm against the legacy `ToString` behaviour
//! with real figures before go-live (rewrite-plan risk #1 — funding/money correctness).

use rust_decimal::{Decimal, RoundingStrategy};

/// Round a money amount to cents the way the legacy did per line.
pub fn to_cents(amount: Decimal) -> Decimal {
    amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// A GST-inclusive amount split into its net and GST parts at `rate_percent` (e.g. 15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GstSplit {
    pub inclusive: Decimal,
    pub net: Decimal,
    pub gst: Decimal,
}

/// Split a GST-inclusive amount: `net = amount*100/(100+rate)` (rounded to cents), `gst = amount−net`.
pub fn gst_split(inclusive: Decimal, rate_percent: Decimal) -> GstSplit {
    let hundred = Decimal::from(100);
    let net = to_cents(inclusive * hundred / (hundred + rate_percent));
    GstSplit {
        inclusive,
        net,
        gst: inclusive - net,
    }
}

/// Patient co-pay for a service line = fee − subsidy, **floored at 0** (accounts-spec §4), to cents.
pub fn copay(fee: Decimal, subsidy: Decimal) -> Decimal {
    let c = fee - subsidy;
    to_cents(if c.is_sign_negative() {
        Decimal::ZERO
    } else {
        c
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn gst_15_percent_splits_exactly() {
        // $115.00 incl @ 15% → $100.00 net + $15.00 GST (= amount * 3/23).
        let s = gst_split(dec!(115.00), dec!(15));
        assert_eq!(s.net, dec!(100.00));
        assert_eq!(s.gst, dec!(15.00));
    }

    #[test]
    fn gst_rounds_per_line_to_cents() {
        // $50.00 incl @ 15% → net 43.478... → 43.48; gst 6.52.
        let s = gst_split(dec!(50.00), dec!(15));
        assert_eq!(s.net, dec!(43.48));
        assert_eq!(s.gst, dec!(6.52));
    }

    #[test]
    fn copay_floored_at_zero() {
        assert_eq!(copay(dec!(45.00), dec!(30.00)), dec!(15.00));
        assert_eq!(copay(dec!(19.50), dec!(25.00)), dec!(0.00)); // subsidy exceeds fee → 0, not negative
    }
}

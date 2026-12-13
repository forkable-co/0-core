//! **Simulate-before-activate** (report §7.3). Before a practice turns a candidate rule set on, replay
//! a cohort of requests through the pure [`crate::engine`] under *both* the current (baseline) rules and
//! the candidate, at the **same** system-owned [`crate::floor`], and aggregate the outcome bucketed by
//! equity dimension. The practice sees who the change lifts — and, crucially, whether it tilts priority
//! toward or away from the most-deprived — *before* it goes live, not after.
//!
//! Pure and deterministic: no I/O, no clock. The caller assembles the `cohort` (`Vec<RequestFacts>`)
//! from recent request history; this module only replays and counts. The headline number is the
//! [`EquityGradient`]: the mean-score gap between the most- and least-deprived buckets, baseline vs
//! candidate — a positive `shift` means the candidate leans *further* toward the deprived
//! (proportionate universalism), a negative one is the inverse-care-law warning sign.
//!
//! What it can *not* show: a candidate can only ever raise priority (the [`crate::engine`] guarantee),
//! so the floor is always respected in both runs ([`SimulationReport::floor_respected`] proves it over
//! the cohort). Deprivation, age and prioritised NZ ethnicity are the report's equity dimensions.
//! Ethnicity is **monitoring only** — carried on [`CohortRequest`] (not [`RequestFacts`]), so the engine
//! never sees it and no rule can key off it — and its small cells are **suppressed** ([`MIN_CELL`]),
//! statistical disclosure control aligned with Māori data sovereignty. See [`crate::ethnicity`].

use crate::engine::{self, Prioritised, RequestFacts, Rule};
use crate::ethnicity::EthnicityGroup;
use crate::floor::{self, RedFlagSet};

/// Small-cell threshold: an ethnicity slice with fewer than this many requests is **suppressed** in the
/// report (counts and means withheld), so a rule change affecting a handful of people in a group can't
/// re-identify them (Māori-data-sovereignty-aligned statistical disclosure control).
pub const MIN_CELL: usize = 6;

/// One request to replay: the engine's [`RequestFacts`] plus a **monitoring-only** ethnicity group. The
/// ethnicity is used solely to bucket the *report* — it is not part of `facts`, so the engine cannot see
/// it and no rule can key priority off it (see [`crate::ethnicity`]).
#[derive(Clone, Debug, Default)]
pub struct CohortRequest {
    pub facts: RequestFacts,
    pub ethnicity: Option<EthnicityGroup>,
}

impl CohortRequest {
    /// A request with no ethnicity recorded (buckets into `unknown`).
    pub fn new(facts: RequestFacts) -> Self {
        Self {
            facts,
            ethnicity: None,
        }
    }
}

/// One request's outcome under a candidate rule set, compared to the baseline, aggregated over a bucket
/// (all requests, or a deprivation / age / ethnicity slice). Means are within-band priority scores.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BucketOutcome {
    /// The slice this row describes (e.g. `"all"`, `"most_deprived_8_10"`, `"maori"`).
    pub bucket: String,
    /// Requests in the slice. `0` when suppressed (see [`BucketOutcome::suppressed`]).
    pub n: usize,
    pub baseline_mean_score: f64,
    pub candidate_mean_score: f64,
    /// `candidate_mean_score - baseline_mean_score`: how much the candidate moves this slice.
    pub score_delta: f64,
    pub baseline_outreach: usize,
    pub candidate_outreach: usize,
    /// Requests whose band the candidate escalated *above* the baseline band (never below — see module
    /// docs).
    pub band_escalations: usize,
    /// True when this is a non-empty slice below [`MIN_CELL`] whose figures are withheld (small-cell
    /// suppression). Only the ethnicity dimension is suppressed; the figures above read `0`.
    pub suppressed: bool,
}

/// The equity headline: the most-deprived-minus-least-deprived mean-score gap, baseline vs candidate.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct EquityGradient {
    pub baseline: f64,
    pub candidate: f64,
    /// `candidate - baseline`. **Positive** = the candidate tilts priority *further* toward the
    /// most-deprived (proportionate universalism). **Negative** = it tilts away (the warning sign).
    pub shift: f64,
}

/// The full preview for a cohort.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SimulationReport {
    pub n: usize,
    /// The whole cohort as one row.
    pub overall: BucketOutcome,
    /// Sliced by NZDep: `unknown`, `least_deprived_1_3`, `mid_4_7`, `most_deprived_8_10`.
    pub by_deprivation: Vec<BucketOutcome>,
    /// Sliced by age: `child_0_14`, `adult_15_64`, `older_65_plus`.
    pub by_age: Vec<BucketOutcome>,
    /// Sliced by prioritised NZ Level-1 ethnicity (monitoring only — never a prioritisation input).
    /// Small cells are suppressed (see [`MIN_CELL`] / [`BucketOutcome::suppressed`]).
    pub by_ethnicity: Vec<BucketOutcome>,
    pub equity_gradient: EquityGradient,
    /// Invariant check over the cohort: every result band, in both runs, is at least its clinical floor.
    /// Always `true` by construction — surfaced so a regression in the engine would fail loudly here.
    pub floor_respected: bool,
}

/// A running tally for one bucket. `Copy` so fixed-size arrays of buckets init cheaply.
#[derive(Clone, Copy, Default)]
struct Acc {
    n: usize,
    base_sum: u64,
    cand_sum: u64,
    base_out: usize,
    cand_out: usize,
    esc: usize,
}

impl Acc {
    fn add(&mut self, baseline: &Prioritised, candidate: &Prioritised) {
        self.n += 1;
        self.base_sum += u64::from(baseline.priority_score);
        self.cand_sum += u64::from(candidate.priority_score);
        self.base_out += usize::from(baseline.flagged_for_outreach);
        self.cand_out += usize::from(candidate.flagged_for_outreach);
        self.esc += usize::from(candidate.band > baseline.band);
    }

    /// Finalise a bucket. When `sensitive` (the ethnicity dimension) and the slice is non-empty but below
    /// [`MIN_CELL`], suppress it: withhold the count and figures so a small group can't be re-identified.
    fn finish(self, bucket: &str, sensitive: bool) -> BucketOutcome {
        if sensitive && self.n > 0 && self.n < MIN_CELL {
            return BucketOutcome {
                bucket: bucket.to_string(),
                n: 0,
                baseline_mean_score: 0.0,
                candidate_mean_score: 0.0,
                score_delta: 0.0,
                baseline_outreach: 0,
                candidate_outreach: 0,
                band_escalations: 0,
                suppressed: true,
            };
        }
        let bmean = mean(self.base_sum, self.n);
        let cmean = mean(self.cand_sum, self.n);
        BucketOutcome {
            bucket: bucket.to_string(),
            n: self.n,
            baseline_mean_score: bmean,
            candidate_mean_score: cmean,
            score_delta: cmean - bmean,
            baseline_outreach: self.base_out,
            candidate_outreach: self.cand_out,
            band_escalations: self.esc,
            suppressed: false,
        }
    }
}

/// Mean of `sum` over `n`, defined as 0 for an empty bucket (rather than NaN).
fn mean(sum: u64, n: usize) -> f64 {
    if n == 0 { 0.0 } else { sum as f64 / n as f64 }
}

/// NZDep decile → bucket index: 0 unknown, 1 least-deprived (1–3), 2 mid (4–7), 3 most-deprived (8–10).
fn dep_idx(decile: Option<u8>) -> usize {
    match decile {
        None => 0,
        Some(d) if d <= 3 => 1,
        Some(d) if d <= 7 => 2,
        Some(_) => 3,
    }
}

/// Age → bucket index: 0 child (0–14), 1 adult (15–64), 2 older (65+).
fn age_idx(age_years: u32) -> usize {
    if age_years < 15 {
        0
    } else if age_years < 65 {
        1
    } else {
        2
    }
}

/// Prioritised ethnicity → bucket index (7 Level-1 groups, 7 = unknown/none).
fn eth_idx(group: Option<EthnicityGroup>) -> usize {
    match group {
        Some(EthnicityGroup::Maori) => 0,
        Some(EthnicityGroup::Pacific) => 1,
        Some(EthnicityGroup::Asian) => 2,
        Some(EthnicityGroup::Melaa) => 3,
        Some(EthnicityGroup::Other) => 4,
        Some(EthnicityGroup::European) => 5,
        Some(EthnicityGroup::Residual) => 6,
        None => 7,
    }
}

/// Replay `cohort` under `baseline` and `candidate` at the same system `red_flags` floor, and aggregate.
/// Pure: same inputs → same report.
pub fn run(
    cohort: &[CohortRequest],
    red_flags: &RedFlagSet,
    baseline: &[Rule],
    candidate: &[Rule],
) -> SimulationReport {
    let mut overall = Acc::default();
    let mut dep = [Acc::default(); 4];
    let mut age = [Acc::default(); 3];
    let mut eth = [Acc::default(); 8];
    let mut floor_respected = true;

    for req in cohort {
        let facts = &req.facts;
        let floor = floor::clinical_floor(red_flags, facts);
        let base = engine::evaluate(baseline, facts, floor);
        let cand = engine::evaluate(candidate, facts, floor);
        floor_respected &= base.band >= floor && cand.band >= floor;

        overall.add(&base, &cand);
        dep[dep_idx(facts.deprivation_decile)].add(&base, &cand);
        age[age_idx(facts.age_years)].add(&base, &cand);
        // Ethnicity buckets the report only — the engine above never saw req.ethnicity.
        eth[eth_idx(req.ethnicity)].add(&base, &cand);
    }

    // Gap = most-deprived (bucket 3) minus least-deprived (bucket 1) mean score, each rule set.
    let base_gap = mean(dep[3].base_sum, dep[3].n) - mean(dep[1].base_sum, dep[1].n);
    let cand_gap = mean(dep[3].cand_sum, dep[3].n) - mean(dep[1].cand_sum, dep[1].n);
    let equity_gradient = EquityGradient {
        baseline: base_gap,
        candidate: cand_gap,
        shift: cand_gap - base_gap,
    };

    let dep_labels = [
        "unknown",
        "least_deprived_1_3",
        "mid_4_7",
        "most_deprived_8_10",
    ];
    let age_labels = ["child_0_14", "adult_15_64", "older_65_plus"];
    let eth_labels = [
        "maori", "pacific", "asian", "melaa", "other", "european", "residual", "unknown",
    ];

    SimulationReport {
        n: overall.n,
        overall: overall.finish("all", false),
        by_deprivation: dep
            .into_iter()
            .zip(dep_labels)
            .map(|(a, l)| a.finish(l, false))
            .collect(),
        by_age: age
            .into_iter()
            .zip(age_labels)
            .map(|(a, l)| a.finish(l, false))
            .collect(),
        // The sensitive dimension: small ethnicity cells are suppressed.
        by_ethnicity: eth
            .into_iter()
            .zip(eth_labels)
            .map(|(a, l)| a.finish(l, true))
            .collect(),
        equity_gradient,
        floor_respected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::UrgencyBand;
    use crate::starter::starter_pack;

    /// A request with the given age, deprivation decile, and (optionally) an open care-gap.
    fn req(age: u32, dep: Option<u8>, gap: bool) -> RequestFacts {
        let mut f = RequestFacts {
            age_years: age,
            deprivation_decile: dep,
            ..Default::default()
        };
        if gap {
            f.open_care_gaps.insert("CVD-RISK".to_string());
        }
        f
    }

    #[test]
    fn empty_cohort_is_a_zero_report() {
        let r = run(&[], &RedFlagSet::new(), &[], &[]);
        assert_eq!(r.n, 0);
        assert_eq!(r.equity_gradient.shift, 0.0);
        assert!(r.floor_respected);
        // All four deprivation buckets present, all empty.
        assert_eq!(r.by_deprivation.len(), 4);
        assert!(r.by_deprivation.iter().all(|b| b.n == 0));
    }

    #[test]
    fn starter_pack_tilts_toward_the_most_deprived() {
        // Baseline: no rules (everyone scores 0). Candidate: the starter pack. A most-deprived patient
        // with an open gap gains DEPRIVATION(15) + OPEN-CARE-GAP(10); a least-deprived one with no gap
        // gains nothing. So the candidate opens a pro-equity gradient the baseline did not have.
        let cohort = [
            CohortRequest::new(req(40, Some(10), true)), // most-deprived, open gap
            CohortRequest::new(req(40, Some(1), false)), // least-deprived, no gap
        ];
        let r = run(&cohort, &RedFlagSet::new(), &[], &starter_pack().rules);

        assert_eq!(r.equity_gradient.baseline, 0.0);
        assert_eq!(r.equity_gradient.candidate, 25.0);
        assert_eq!(r.equity_gradient.shift, 25.0);
        assert!(r.floor_respected);

        let most = &r.by_deprivation[3];
        assert_eq!(most.n, 1);
        assert_eq!(most.candidate_mean_score, 25.0);
        assert_eq!(most.score_delta, 25.0);
    }

    #[test]
    fn band_escalations_are_counted_not_reversed() {
        // An 80-year-old presenting with a fall: the starter pack escalates to SameDay; the empty
        // baseline leaves them at the Routine floor. That is one escalation, and the floor still holds.
        let mut f = req(80, None, false);
        f.presenting_codes.insert("FALL".to_string());
        let r = run(
            &[CohortRequest::new(f)],
            &RedFlagSet::new(),
            &[],
            &starter_pack().rules,
        );

        assert_eq!(r.overall.band_escalations, 1);
        assert_eq!(r.by_age[2].n, 1); // older bucket
        assert!(r.floor_respected);
    }

    #[test]
    fn a_red_flag_floor_holds_under_both_rule_sets() {
        let red_flags = RedFlagSet::new().with("CHEST-PAIN", UrgencyBand::Emergency);
        let mut f = req(50, Some(5), false);
        f.presenting_codes.insert("CHEST-PAIN".to_string());
        let r = run(
            &[CohortRequest::new(f)],
            &red_flags,
            &starter_pack().rules,
            &starter_pack().rules,
        );
        assert!(r.floor_respected);
        // No escalation beyond the floor either rule set forces — both land at Emergency.
        assert_eq!(r.overall.band_escalations, 0);
    }

    #[test]
    fn ethnicity_buckets_report_but_small_cells_are_suppressed() {
        // 6 Māori requests (>= MIN_CELL) + 2 European (< MIN_CELL), all most-deprived with an open gap.
        let mut cohort: Vec<CohortRequest> = (0..6)
            .map(|_| CohortRequest {
                facts: req(40, Some(10), true),
                ethnicity: Some(EthnicityGroup::Maori),
            })
            .collect();
        cohort.extend((0..2).map(|_| CohortRequest {
            facts: req(40, Some(10), true),
            ethnicity: Some(EthnicityGroup::European),
        }));

        let r = run(&cohort, &RedFlagSet::new(), &[], &starter_pack().rules);

        let maori = r.by_ethnicity.iter().find(|b| b.bucket == "maori").unwrap();
        assert!(!maori.suppressed);
        assert_eq!(maori.n, 6);
        assert_eq!(maori.candidate_mean_score, 25.0); // DEPRIVATION(15) + OPEN-CARE-GAP(10)

        // European cell has only 2 — suppressed: flagged, figures withheld.
        let european = r
            .by_ethnicity
            .iter()
            .find(|b| b.bucket == "european")
            .unwrap();
        assert!(european.suppressed);
        assert_eq!(european.n, 0);
        assert_eq!(european.candidate_mean_score, 0.0);

        // Ethnicity is monitoring-only: it did not change the engine's scores (the deprivation gradient
        // and overall mean reflect all 8, regardless of ethnicity).
        assert_eq!(r.overall.n, 8);
        assert_eq!(r.overall.candidate_mean_score, 25.0);
    }
}

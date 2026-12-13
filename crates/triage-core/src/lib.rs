//! # triage-core — the pure allocation-list / triage prioritisation domain
//!
//! A practice-defined, **deterministic rules engine** over a care request's facts, under a
//! **system-owned clinical-urgency floor** no practice rule can lower — the need-ranked replacement
//! for first-come / price-first booking. Everything here is pure (no persistence, no kernel, no
//! clock): the caller supplies the facts, the rules and the floor inputs.
//!
//! - [`engine`] — [`evaluate`] ranks a [`RequestFacts`] against a practice's [`Rule`]s, starting every
//!   request at its floor band; rules can only raise priority.
//! - [`floor`] — the system-owned clinical-urgency floor (red-flag → minimum [`UrgencyBand`]).
//! - [`model`] — the allocation item / status / disposition value types.
//! - [`ethnicity`] — the equity grouping, kept out of [`engine::RequestFacts`] so no rule can key off it.
//! - [`simulate`] — run a cohort through the engine under baseline vs candidate rules and aggregate.
//! - [`starter`] — an illustrative starter rule-pack a practice can adopt or fork.
//!
//! Persistence, the kernel wiring and the deprivation-source port live in a consuming app's adapter.

pub mod engine;
pub mod ethnicity;
pub mod floor;
pub mod model;
pub mod simulate;
pub mod starter;

pub use engine::{
    Condition, ConsultMode, Effect, Fired, Prioritised, RequestFacts, Rule, UrgencyBand, evaluate,
};
pub use ethnicity::EthnicityGroup;
pub use floor::{RedFlagSet, clinical_floor};
pub use model::{AllocationItem, AllocationStatus, Disposition};
pub use simulate::{BucketOutcome, CohortRequest, EquityGradient, SimulationReport};
pub use starter::{StarterPack, starter_pack};

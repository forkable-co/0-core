//! # proactive-core — the pure proactive-care (recall / care-gap) domain
//!
//! A deterministic rules engine that derives which patients are **due** for a recall or screening
//! from caller-supplied [`PatientFacts`] and a practice's [`Rule`]s. Pure: no persistence, no kernel,
//! no clock — the caller passes the facts and the as-of date.
//!
//! - [`engine`] — evaluates [`Rule`]s against [`PatientFacts`] to produce [`DueRecall`] [`Trigger`]s.
//! - [`model`] — the [`Recall`] value type.
//!
//! Persistence, the kernel wiring and the scheduling of recalls live in a consuming app's adapter.

pub mod engine;
pub mod model;

pub use engine::{DueRecall, PatientFacts, Rule, Trigger};
pub use model::Recall;

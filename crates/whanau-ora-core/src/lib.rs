//! `whanau-ora-core` — the pure Whānau Ora planning domain.
//!
//! This is the authoritative, persistence-free implementation of the Whānau Ora planning workflow: the
//! `Case` aggregate and its command/rule set ([`model`]), the reviewed-assessment and funding state
//! machine, the LLM-suggestion allowlist ([`suggestions`]), and the versioned reporting catalog with
//! its field validation and XLSX export ([`reporting`], [`workbook`]).
//!
//! It is platform-free: the aggregate is an in-memory value, authorization is by an injected
//! [`model::Actor`], and failures are this crate's own [`Error`] — no database, tenancy or kernel. A
//! consuming app supplies storage in an **adapter** crate and maps domain errors onto its own
//! taxonomy. The tests in `tests/domain.rs` are the conformance spec; reference data (indicators,
//! questions, report field dictionaries) ships versioned in `data/catalog.json`.

mod error;
pub mod model;
pub mod reporting;
pub mod suggestions;
pub mod workbook;

pub use error::{Error, Result};
pub use model::*;

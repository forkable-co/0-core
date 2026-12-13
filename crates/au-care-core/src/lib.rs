//! Australian NDIS and Aged Care (Support at Home & CHSP) domain: client profiles, service
//! agreements, plans, goals, real-time AUD budget calculations, explainable shift rostering, and
//! workforce-compliance rules. Strictly separate from NZ NHI, NZ subsidy, and NZ GST.
//!
//! Pure and platform-free: no persistence, tenancy, or app kernel. An app adds a storage adapter
//! and maps [`Error`] onto its own error type (the care0 `au-care` crate is the reference adapter).

pub mod compliance;
pub mod finance;
pub mod model;
pub mod rostering;

pub use compliance::*;
pub use finance::*;
pub use model::*;
pub use rostering::*;

/// Domain error. The caller-facing distinction only: a bad input ([`Error::Invalid`]) versus a
/// missing capability ([`Error::Forbidden`]). An adapter maps these 1:1 onto its kernel error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A malformed or out-of-range input, with a short, safe message.
    #[error("{0}")]
    Invalid(String),
    /// The actor lacks a required capability/scope.
    #[error("{0}")]
    Forbidden(String),
}

/// Convenience alias for a fallible domain operation.
pub type Result<T> = core::result::Result<T, Error>;

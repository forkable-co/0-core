//! The domain error type for the pure Whānau Ora core — no dependency on any platform kernel.
//!
//! The aggregate and the reporting/suggestion rules produce only two kinds of failure: a validation
//! or invariant breach (`Invalid`) and an authorization denial (`Forbidden`). A persistence adapter
//! maps these onto its own error taxonomy at the boundary.

/// A failure from the pure domain layer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A validation or invariant breach — the input or the requested transition is not allowed.
    #[error("{0}")]
    Invalid(String),
    /// The actor lacks the permission the operation requires.
    #[error("forbidden: {0}")]
    Forbidden(String),
}

/// Result alias for the domain layer.
pub type Result<T> = std::result::Result<T, Error>;

//! # eps-core — the pure NZePS e-prescribing core (offline)
//!
//! The portable heart of NZePS e-prescribing, with **no network, no database, no kernel**:
//!
//! - [`scid`] — the SCID token generator (byte-exact port of the legacy algorithm; the pharmacy scan
//!   depends on it),
//! - [`cda`] — the CDA R2 prescription document and the `<NZePSMessage>`/`<HIEMessage>` envelope,
//! - [`codec`] — the per-item payload seam ([`codec::SandboxCodec`] is a pass-through; a conformant
//!   AES/compression codec drops in behind [`codec::EpsPayloadCodec`]),
//! - [`model`] — the `EpsScript`/`EpsScriptItem` value types,
//! - [`lifecycle`] — the typed script/item status state machine (illegal transitions are refused).
//!
//! Persistence, the kernel wiring and the auto-mint reactor live in a consuming app's adapter; this
//! crate is everything that is pure.

pub mod cda;
pub mod codec;
pub mod lifecycle;
pub mod model;
pub mod scid;

pub use cda::{
    CdaFacility, CdaItem, CdaPatient, CdaPrescriber, FunctionType, PrescriptionDocument,
    build_hie_message,
};
pub use codec::{EpsPayloadCodec, SandboxCodec};
pub use lifecycle::{ItemStatus, ScriptStatus};
pub use model::{EpsScript, EpsScriptItem};

/// Semantic version of the NZePS message/contract surface this crate implements.
pub const CONTRACT_VERSION: &str = "0.1.0";

/// Errors from the eps core. Phase A rarely errors (XML build is infallible); the codec and later
/// transport/lifecycle phases carry the real failure modes.
#[derive(Debug, thiserror::Error)]
pub enum EpsError {
    /// A payload could not be encoded/decoded by the codec (crypto/compression failure).
    #[error("eps codec error: {0}")]
    Codec(String),
    /// A message was structurally invalid.
    #[error("eps message error: {0}")]
    Message(String),
}

pub type EpsResult<T> = Result<T, EpsError>;

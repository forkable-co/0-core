//! Pure consent-ledger domain for the 0 suite.
//!
//! The consent ledger is the authorization source of truth: the patient owns the record, and every
//! other party — clinician, plugin, AI — holds a typed, scoped grant recorded in an append-only,
//! hash-chained, signed ledger. This crate is the vocabulary and the rules, free of persistence,
//! tenancy and platform:
//!
//! - [`model`] — the grant/data-kind/posture types and the `scope_covers` grammar.
//! - [`ledger`] — the hash-chain encoding and the Ed25519 [`Signer256`](ledger::Signer256).
//! - [`authz`] — the access rules ([`has_active_grant`](authz::has_active_grant)) and chain
//!   verification ([`verify_chain`](authz::verify_chain)).
//!
//! A consuming app's adapter brings the storage (the advisory-locked append), the signing-seed /
//! reader-state key sourcing, and the event/kernel wiring.

pub mod authz;
pub mod ledger;
pub mod model;

pub use ledger::{GENESIS, HashInput, Signer256, entry_hash, verify_with};
pub use model::{
    Action, DataKind, GrantType, Grantee, LedgerEntry, ManifestEntry, NewGrant, Posture,
    ReaderState, scope_covers,
};

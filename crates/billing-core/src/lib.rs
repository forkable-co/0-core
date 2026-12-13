//! # billing-core — the pure money / GST domain
//!
//! Exact-decimal money arithmetic and the account-transaction value types for primary-care billing:
//! co-pay = fee − subsidy floored at 0, **date-driven GST derived (not stored)**, and the
//! invoice/payment/allocation transaction model. Pure (no persistence, no kernel): the GST rate is a
//! function of the service date, and amounts are exact [`rust_decimal::Decimal`].
//!
//! - [`money`] — exact-decimal helpers and the date-driven [`money::GstSplit`].
//! - [`model`] — the [`model::Transaction`] / [`model::InvoiceLine`] / [`model::NewLine`] value types.
//!
//! Persistence (the polymorphic `trans` table), the kernel wiring and the balance queries live in a
//! consuming app's adapter.

pub mod model;
pub mod money;

pub use model::{InvoiceLine, NewLine, Transaction};
pub use money::GstSplit;

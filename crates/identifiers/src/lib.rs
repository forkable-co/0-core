//! New Zealand health identifier validation.
//!
//! - NHI (National Health Index) check digit — the **mod-23** algorithm of the current NZ standard,
//!   **HISO 10046**, for both the old and new NHI formats.
//! - CSC / HUHC card check digit.
//!
//! ⚠️ The NHI new-format algorithm follows the HISO 10046 mod-23 spec; the self-consistency tests
//! below lock the algorithm but are **not** a substitute for validating against official HISO test
//! vectors before production use.

pub mod card;
pub mod ihi;
pub mod nhi;

pub use card::valid_card_check_digit;
pub use ihi::Ihi;
pub use nhi::{Nhi, NhiError, generate_old, is_valid_nhi, validate_nhi};

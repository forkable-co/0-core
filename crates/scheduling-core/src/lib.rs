//! # scheduling-core — the pure availability / slot-computation domain
//!
//! The portable heart of appointment scheduling, with no persistence or kernel:
//!
//! - [`slots`] — free-slot computation over availability windows and busy intervals, with the
//!   [`slots::BookingError`] validation result.
//! - [`tz`] — practice wall-clock ↔ UTC conversion and day-bounds (roster minutes are local time).
//! - [`roster`] — turning roster rules + exceptions into concrete availability windows for a date,
//!   then reusing [`slots`] to compute free slots.
//! - [`resource`] — the resource / roster domain value types (clinics, reservations, rules).
//! - [`model`] — the [`model::Availability`] view type.
//!
//! Persistence (the roster store), the kernel wiring and the booking board live in a consuming app's
//! adapter.

pub mod roster;
pub mod slots;
pub mod tz;

mod model;
mod resource;

pub use model::Availability;
pub use resource::{
    ClinicAssignment, Reservation, Resource, ResourceKind, RosterException, RosterRule,
};

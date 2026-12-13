//! A pure, dependency-free **HL7v2.x** reader for inbound clinical messages — and a typed projection
//! of the one message that matters first: the lab result, **`ORU^R01`**.
//!
//! Two layers, mirroring the two things the edge normaliser needs:
//!
//! - [`tokenizer`] — the generic v2 structure. A [`Message`](tokenizer::Message) is segments split on
//!   the segment terminator, each a [`Segment`](tokenizer::Segment) of fields → components → repeats →
//!   subcomponents, using the encoding characters declared in `MSH-1`/`MSH-2` (the `MSH` field-offset
//!   quirk is handled so `MSH-n` reads uniformly). Escape sequences are decoded on read.
//! - [`oru`] — [`oru::parse_oru`] turns the raw message into an [`oru::OruMessage`]: the patient NHI,
//!   the sending facility, and one [`oru::LabReport`] per `OBR` (panel) carrying its `OBX` analytes
//!   with value, units, reference range, abnormal flag and result status.
//!
//! Nothing here touches the database, the event bus or the record. Parsing is total: malformed input
//! is an [`Hl7Error`], never a panic. Mapping a [`LabReport`] into the orders closed loop and the
//! longitudinal record is the gateway's job (Phase B).

pub mod oru;
pub mod tokenizer;

pub use oru::{LabObservation, LabReport, OruMessage, ResultStatus, parse_oru};
pub use tokenizer::{Message, Segment, Separators};

/// Why a message could not be read or projected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hl7Error {
    /// The message did not begin with an `MSH` segment.
    MissingMsh,
    /// The message was empty or had no usable segments.
    Empty,
    /// `parse_oru` was given a message whose `MSH-9` message type is not `ORU`.
    NotOru(String),
}

impl core::fmt::Display for Hl7Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Hl7Error::MissingMsh => write!(f, "message does not start with an MSH segment"),
            Hl7Error::Empty => write!(f, "message is empty"),
            Hl7Error::NotOru(t) => write!(f, "message type is not ORU (got {t:?})"),
        }
    }
}

impl std::error::Error for Hl7Error {}

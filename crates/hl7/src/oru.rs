//! Projection of an `ORU^R01` (observation result) message into a typed [`OruMessage`].
//!
//! An `ORU` carries one patient and one or more **reports** (each an `OBR` panel — FBC, U&E, …), and
//! each report carries one or more **observations** (each an `OBX` analyte — Hb, WCC, …). We preserve
//! that shape: [`OruMessage`] → `Vec<`[`LabReport`]`>` → `Vec<`[`LabObservation`]`>`, so the gateway
//! can file the report into the orders closed loop (report-level) *and* record each analyte as a
//! coded observation in the longitudinal record.
//!
//! Resolution keys follow *correlate, don't match*: the patient is the **NHI** (`PID-3`) and the
//! order is the **placer order number** (`ORC-2`/`OBR-2`) that the lab echoes back — never the
//! patient's name and date of birth.

use crate::Hl7Error;
use crate::tokenizer::Message;

/// The processing/result status of a report or observation (`OBR-25` / `OBX-11`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ResultStatus {
    /// `P` — preliminary; a final/corrected version is expected.
    Preliminary,
    /// `F` — final.
    Final,
    /// `C` — corrected; supersedes an earlier version.
    Corrected,
    /// Any other status code, kept verbatim.
    Other(String),
    /// No status was present.
    #[default]
    Unknown,
}

impl ResultStatus {
    fn from_code(code: Option<&str>) -> ResultStatus {
        match code.map(str::trim) {
            None | Some("") => ResultStatus::Unknown,
            Some("P") => ResultStatus::Preliminary,
            Some("F") => ResultStatus::Final,
            Some("C") => ResultStatus::Corrected,
            Some(other) => ResultStatus::Other(other.to_string()),
        }
    }
}

/// One analyte — an `OBX` segment.
#[derive(Clone, Debug, Default)]
pub struct LabObservation {
    /// `OBX-2` value type (`NM` numeric, `SN` structured numeric, `ST`/`TX`/`CE` text/coded).
    pub value_type: Option<String>,
    /// `OBX-3` observation identifier (code, display, and the coding system, e.g. `LN` for LOINC).
    pub code: Option<String>,
    pub display: Option<String>,
    pub code_system: Option<String>,
    /// `OBX-5` observed value, as text (the gateway decides numeric vs text from `value_type`).
    pub value: Option<String>,
    /// `OBX-6` units.
    pub units: Option<String>,
    /// `OBX-7` reference range.
    pub reference_range: Option<String>,
    /// `OBX-8` abnormal flag (`A`, `H`, `L`, `N`, `AR`, …).
    pub abnormal_flag: Option<String>,
    /// `OBX-11` observation result status.
    pub status: ResultStatus,
    /// `NTE` comments attached to this observation.
    pub notes: Vec<String>,
}

impl LabObservation {
    /// `OBX-5` as a number when the value type is numeric and it parses. Convenience for the gateway;
    /// does not decide filing.
    pub fn numeric_value(&self) -> Option<f64> {
        let is_numeric = matches!(self.value_type.as_deref(), Some("NM") | Some("SN"));
        if !is_numeric {
            return None;
        }
        self.value.as_deref()?.trim().parse::<f64>().ok()
    }

    /// Abnormal per the care0 rule (ported from the legacy `ABNORM!='AR'` with an explicit `N` read as
    /// normal): a flag is present and is neither `N` (normal) nor `AR` (reviewed/annotation).
    pub fn is_abnormal(&self) -> bool {
        matches!(self.abnormal_flag.as_deref(), Some(f) if !f.is_empty() && f != "N" && f != "AR")
    }
}

/// One report — an `OBR` panel and the `OBX` observations that follow it.
#[derive(Clone, Debug, Default)]
pub struct LabReport {
    /// `ORC-2` / `OBR-2` placer order number — our order id, the closed-loop correlation key.
    pub placer_order_number: Option<String>,
    /// `OBR-3` filler order number — the lab's own id.
    pub filler_order_number: Option<String>,
    /// `OBR-4` universal service identifier (panel code + display).
    pub service_code: Option<String>,
    pub service_display: Option<String>,
    /// `OBR-7` observation date/time, as the raw HL7 timestamp (the gateway parses it).
    pub observed_at: Option<String>,
    /// `OBR-25` result status.
    pub status: ResultStatus,
    pub observations: Vec<LabObservation>,
    /// `NTE` comments attached to the report (before any `OBX`).
    pub notes: Vec<String>,
}

impl LabReport {
    /// Any analyte abnormal → the report is abnormal (OR-reduce).
    pub fn is_abnormal(&self) -> bool {
        self.observations.iter().any(LabObservation::is_abnormal)
    }
}

/// A parsed `ORU^R01`: the patient, the sender, and the reports it carries.
#[derive(Clone, Debug, Default)]
pub struct OruMessage {
    /// `MSH-10` message control id — a stable key for de-duplication.
    pub message_control_id: Option<String>,
    /// `MSH-4` sending facility (the HPI agency / lab).
    pub sending_facility: Option<String>,
    /// `PID-3` patient NHI (first identifier repeat).
    pub patient_nhi: Option<String>,
    pub reports: Vec<LabReport>,
}

impl OruMessage {
    /// Any report abnormal → the message is abnormal. This is the message-level flag the inbox triage
    /// consumes to decide auto-file vs worklist.
    pub fn is_abnormal(&self) -> bool {
        self.reports.iter().any(LabReport::is_abnormal)
    }
}

/// Parse a raw HL7v2 `ORU^R01` message into an [`OruMessage`].
///
/// Returns [`Hl7Error::NotOru`] if `MSH-9` is not an `ORU`, so the caller can route a non-result
/// message down the generic inbox path instead. Parsing is otherwise lenient: missing optional
/// fields become `None`, and observations before any `OBR` are attached to an implicit report, so a
/// slightly irregular real-world message still yields what it does carry rather than nothing.
pub fn parse_oru(raw: &str) -> Result<OruMessage, Hl7Error> {
    let msg = Message::parse(raw)?;

    let msh = msg.segment("MSH").ok_or(Hl7Error::MissingMsh)?;
    let msg_type = msg.component(msh, 9, 1);
    if msg_type.as_deref() != Some("ORU") {
        let full = msh.field(9).unwrap_or("").to_string();
        return Err(Hl7Error::NotOru(full));
    }

    let mut out = OruMessage {
        message_control_id: msg.field_text(msh, 10),
        sending_facility: msg.component(msh, 4, 1).or_else(|| msg.field_text(msh, 4)),
        patient_nhi: None,
        reports: Vec::new(),
    };

    let mut current_placer: Option<String> = None; // last ORC-2 seen
    let mut reports: Vec<LabReport> = Vec::new();

    for seg in &msg.segments {
        match seg.name.as_str() {
            "PID" => {
                if out.patient_nhi.is_none() {
                    out.patient_nhi = msg.component(seg, 3, 1);
                }
            }
            "ORC" => {
                current_placer = msg.component(seg, 2, 1);
            }
            "OBR" => {
                let placer = msg.component(seg, 2, 1).or_else(|| current_placer.clone());
                reports.push(LabReport {
                    placer_order_number: placer,
                    filler_order_number: msg.component(seg, 3, 1),
                    service_code: msg.component(seg, 4, 1),
                    service_display: msg.component(seg, 4, 2),
                    observed_at: msg.field_text(seg, 7),
                    status: ResultStatus::from_code(msg.component(seg, 25, 1).as_deref()),
                    observations: Vec::new(),
                    notes: Vec::new(),
                });
            }
            "OBX" => {
                let obs = LabObservation {
                    value_type: msg.field_text(seg, 2),
                    code: msg.component(seg, 3, 1),
                    display: msg.component(seg, 3, 2),
                    code_system: msg.component(seg, 3, 3),
                    value: msg.field_text(seg, 5),
                    units: msg.component(seg, 6, 1).or_else(|| msg.field_text(seg, 6)),
                    reference_range: msg.field_text(seg, 7),
                    abnormal_flag: msg.field_text(seg, 8),
                    status: ResultStatus::from_code(msg.field_text(seg, 11).as_deref()),
                    notes: Vec::new(),
                };
                ensure_report(&mut reports, &current_placer)
                    .observations
                    .push(obs);
            }
            "NTE" => {
                if let Some(note) = msg.field_text(seg, 3) {
                    attach_note(&mut reports, note);
                }
            }
            _ => {}
        }
    }

    out.reports = reports;
    Ok(out)
}

/// The report an `OBX` belongs to: the most recent one, or a fresh implicit report (carrying the
/// current placer) when an observation arrives before any `OBR`. Panic-free — a last element is
/// guaranteed by the `push` above, and we index it rather than unwrap an `Option`.
fn ensure_report<'a>(
    reports: &'a mut Vec<LabReport>,
    current_placer: &Option<String>,
) -> &'a mut LabReport {
    if reports.is_empty() {
        reports.push(LabReport {
            placer_order_number: current_placer.clone(),
            ..LabReport::default()
        });
    }
    let last = reports.len() - 1; // non-empty by construction
    &mut reports[last]
}

/// Attach an `NTE` note to the current observation if there is one, else to the current report.
fn attach_note(reports: &mut [LabReport], note: String) {
    if let Some(report) = reports.last_mut() {
        if let Some(obs) = report.observations.last_mut() {
            obs.notes.push(note);
        } else {
            report.notes.push(note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A representative two-panel ORU: an FBC with an abnormal haemoglobin, and a normal sodium,
    // echoing our placer order number ORD-4417 and the patient's NHI.
    const ORU: &str = concat!(
        "MSH|^~\\&|LABLINK|MEDLAB^NZLMEDLAB^HPI|CARE0||20260115093000||ORU^R01|MSG0001|P|2.4\r",
        "PID|1||ABC1234^^^NHI||Ngata^Hine||19550607|F\r",
        "ORC|RE|ORD-4417|FIL-9001\r",
        "OBR|1|ORD-4417|FIL-9001|FBC^Full Blood Count^L|||20260115081500|||||||||||||||20260115093000|||F\r",
        "OBX|1|NM|718-7^Haemoglobin^LN||103|g/L|115-155|L|||F\r",
        "OBX|2|NM|789-8^Erythrocytes^LN||4.1|10*12/L|3.8-4.8|N|||F\r",
        "NTE|1||Slightly low Hb, review.\r",
        "OBR|2|ORD-4418|FIL-9002|SODIUM^Serum Sodium^L|||20260115081500|||||||||||||||20260115093000|||F\r",
        "OBX|1|NM|2951-2^Sodium^LN||140|mmol/L|135-145|N|||F\r",
    );

    #[test]
    fn projects_patient_sender_and_control_id() {
        let o = parse_oru(ORU).expect("parse");
        assert_eq!(o.patient_nhi.as_deref(), Some("ABC1234"));
        assert_eq!(o.sending_facility.as_deref(), Some("MEDLAB"));
        assert_eq!(o.message_control_id.as_deref(), Some("MSG0001"));
    }

    #[test]
    fn splits_into_two_reports_with_their_observations() {
        let o = parse_oru(ORU).expect("parse");
        assert_eq!(o.reports.len(), 2);
        let fbc = &o.reports[0];
        assert_eq!(fbc.placer_order_number.as_deref(), Some("ORD-4417"));
        assert_eq!(fbc.filler_order_number.as_deref(), Some("FIL-9001"));
        assert_eq!(fbc.service_code.as_deref(), Some("FBC"));
        assert_eq!(fbc.service_display.as_deref(), Some("Full Blood Count"));
        assert_eq!(fbc.status, ResultStatus::Final);
        assert_eq!(fbc.observations.len(), 2);
        let sodium = &o.reports[1];
        assert_eq!(sodium.placer_order_number.as_deref(), Some("ORD-4418"));
        assert_eq!(sodium.observations.len(), 1);
    }

    #[test]
    fn maps_an_observation_fully() {
        let o = parse_oru(ORU).expect("parse");
        let hb = &o.reports[0].observations[0];
        assert_eq!(hb.code.as_deref(), Some("718-7"));
        assert_eq!(hb.display.as_deref(), Some("Haemoglobin"));
        assert_eq!(hb.code_system.as_deref(), Some("LN"));
        assert_eq!(hb.value.as_deref(), Some("103"));
        assert_eq!(hb.numeric_value(), Some(103.0));
        assert_eq!(hb.units.as_deref(), Some("g/L"));
        assert_eq!(hb.reference_range.as_deref(), Some("115-155"));
        assert_eq!(hb.abnormal_flag.as_deref(), Some("L"));
        assert!(hb.is_abnormal());
    }

    #[test]
    fn abnormality_or_reduces_and_respects_n_and_ar() {
        let o = parse_oru(ORU).expect("parse");
        // FBC has an L (abnormal) → report + message abnormal.
        assert!(o.reports[0].is_abnormal());
        assert!(o.is_abnormal());
        // Sodium is all N → not abnormal.
        assert!(!o.reports[1].is_abnormal());
        // Erythrocytes flagged N → not abnormal.
        assert!(!o.reports[0].observations[1].is_abnormal());
    }

    #[test]
    fn notes_attach_to_the_current_observation() {
        let o = parse_oru(ORU).expect("parse");
        // NTE after the second OBX of the FBC attaches to that observation.
        assert_eq!(
            o.reports[0].observations[1].notes,
            vec!["Slightly low Hb, review.".to_string()]
        );
    }

    #[test]
    fn corrected_status_is_recognised() {
        let raw = ORU.replace("|||F\r", "|||C\r");
        let o = parse_oru(&raw).expect("parse");
        assert_eq!(o.reports[0].observations[0].status, ResultStatus::Corrected);
    }

    #[test]
    fn non_oru_is_rejected() {
        let adt = "MSH|^~\\&|X|Y|CARE0||20260101000000||ADT^A01|M1|P|2.4\r";
        assert!(matches!(parse_oru(adt), Err(Hl7Error::NotOru(_))));
    }
}

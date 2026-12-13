//! # CDA R2 prescription document + the NZePS/HIE envelope
//!
//! Faithful port of the legacy CDA structure (`src/GP2GP/ePrescribing/PrescriptionDocument.cs`,
//! `Prescription.cs`, `Patient.cs`, `GP2GP/Custodian.cs`) and the Simpl/HIE envelope
//! (`SimplMessageCodec.cs`). All OIDs, template ids, LOINC codes and date formats below are taken
//! **verbatim from the decompiled source** (not recalled). The per-item payload encryption is
//! deliberately **not** here — it is the [`crate::codec::EpsPayloadCodec`] seam (Phase C).
//!
//! Scope (Phase A): the header + the clinically load-bearing item body (drug code, dose, supply
//! quantity) + the `<NZePSMessage>`/`<HIEMessage>` envelope structure. Richer item detail
//! (ingredients, timing, endorsements, dispense history, supply orders) are extension points.

use time::macros::format_description;
use time::{Date, OffsetDateTime};

use crate::EpsResult;
use crate::codec::EpsPayloadCodec;

// --- OIDs / fixed codes (verbatim from the decompiled source) ---
const HL7_V3_NS: &str = "urn:hl7-org:v3";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
const TYPE_ID_ROOT: &str = "2.16.840.1.113883.1.3";
const TYPE_ID_EXT: &str = "POCD_HD000040";
const TEMPLATE_HEADER: &str = "2.16.840.1.113883.2.18.7.5";
const TEMPLATE_PRESCRIPTION: &str = "2.16.840.1.113883.2.18.7.12";
const DOC_CODE: &str = "29305-0";
const LOINC_OID: &str = "2.16.840.1.113883.6.1";
const LOINC_NAME: &str = "LOINC STATIC";
const CONFIDENTIALITY_OID: &str = "2.16.840.1.113883.5.25";
const SETID_ROOT: &str = "2.16.840.1.113883.2.18.36";
const SECTION_CODE: &str = "10160-0";
const NHI_OID: &str = "2.16.840.1.113883.2.18.2";
const GENDER_OID: &str = "2.16.840.1.113883.5.1";
const HPI_PERSON_OID: &str = "2.16.840.1.113883.2.18.3.1";
const HPI_FACILITY_OID: &str = "2.16.840.1.113883.2.18.3.2";
const HIE_RECEIVER_BROKER: &str = "00000";

/// Create vs Update (`FunctionType`). An Update carries a `relatedDocument` (not modelled in Phase A).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunctionType {
    Create,
    Update,
}

/// The patient (`recordTarget`): NHI + name + gender code (`M`/`F`/`UN`) + DOB.
#[derive(Clone, Debug)]
pub struct CdaPatient {
    pub nhi: String,
    pub family: String,
    pub given: String,
    pub gender: String,
    pub dob: Date,
}

/// The prescriber (`author`): HPI CPN + name.
#[derive(Clone, Debug)]
pub struct CdaPrescriber {
    pub hpi_cpn: String,
    pub family: String,
    pub given: String,
}

/// The facility (`custodian`): HPI facility id + organisation name.
#[derive(Clone, Debug)]
pub struct CdaFacility {
    pub hpi_facility: String,
    pub name: String,
}

/// One prescribed item (a `substanceAdministration` request in the prescription section).
#[derive(Clone, Debug)]
pub struct CdaItem {
    /// 1-based position; forms the per-item SCID suffix (`<SCID>-<sequence>`).
    pub sequence: u32,
    /// Drug code (NZULM/NZMT → SNOMED) and the system it is in.
    pub drug_code: String,
    pub drug_system_oid: String,
    pub drug_name: String,
    pub dose_quantity: Option<f64>,
    pub dose_unit: Option<String>,
    /// Patient instructions / Sig.
    pub sig: Option<String>,
    /// Mitte (quantity to supply) + its unit.
    pub supply_quantity: Option<f64>,
    pub supply_unit: Option<String>,
}

/// A prescription document to be rendered to CDA R2 and lodged with NZePS.
#[derive(Clone, Debug)]
pub struct PrescriptionDocument {
    /// Document GUID (`id`). Caller-supplied so output is deterministic/snapshot-testable.
    pub id: String,
    pub scid: String,
    pub original_scid: Option<String>,
    pub version_number: u32,
    pub document_date: OffsetDateTime,
    pub function_type: FunctionType,
    pub patient: CdaPatient,
    pub author: CdaPrescriber,
    pub custodian: CdaFacility,
    pub items: Vec<CdaItem>,
}

impl PrescriptionDocument {
    /// Render the full CDA document (header + every item) to an XML string.
    pub fn to_cda_xml(&self) -> String {
        self.render(&self.items.iter().collect::<Vec<_>>(), &self.scid)
    }

    /// Render a per-item CDA (header + one item), with the item's SCID suffix (`<SCID>-<seq>`), as
    /// the legacy `CDA_Builder` does before encrypting each item into `<WFItems>`.
    fn render_item(&self, item: &CdaItem) -> String {
        let scid = format!("{}-{}", self.scid, item.sequence);
        self.render(&[item], &scid)
    }

    fn render(&self, items: &[&CdaItem], scid: &str) -> String {
        let eff = fmt_odt(self.document_date, Dt::Second);
        let author_time = fmt_odt(self.document_date, Dt::Second);
        let mut body = String::new();
        for it in items {
            body.push_str(&render_item_entry(it));
        }
        format!(
            concat!(
                "<ClinicalDocument xmlns=\"{ns}\" xmlns:xsi=\"{xsi}\">",
                "<typeId root=\"{tir}\" extension=\"{tie}\"/>",
                "<templateId root=\"{th}\"/>",
                "<templateId root=\"{tp}\"/>",
                "<id root=\"{id}\"/>",
                "<code code=\"{dc}\" codeSystem=\"{loinc}\" codeSystemName=\"{ln}\" displayName=\"Medication prescribed\"/>",
                "<title>Prescription Order</title>",
                "<effectiveTime value=\"{eff}\"/>",
                "<confidentialityCode code=\"N\" codeSystem=\"{conf}\"/>",
                "<languageCode code=\"en-NZ\"/>",
                "<setId root=\"{sidr}\" extension=\"{scid}\"/>",
                "<versionNumber value=\"{ver}\"/>",
                "{record_target}",
                "{author}",
                "{custodian}",
                "<component><structuredBody><component><section>",
                "<code code=\"{sc}\" codeSystem=\"{loinc}\" codeSystemName=\"{ln}\"/>",
                "<title>Prescribing Activity</title>",
                "{body}",
                "</section></component></structuredBody></component>",
                "</ClinicalDocument>",
            ),
            ns = HL7_V3_NS,
            xsi = XSI_NS,
            tir = TYPE_ID_ROOT,
            tie = TYPE_ID_EXT,
            th = TEMPLATE_HEADER,
            tp = TEMPLATE_PRESCRIPTION,
            id = xesc(&self.id),
            dc = DOC_CODE,
            loinc = LOINC_OID,
            ln = LOINC_NAME,
            eff = eff,
            conf = CONFIDENTIALITY_OID,
            sidr = SETID_ROOT,
            scid = xesc(scid),
            ver = self.version_number,
            record_target = render_record_target(&self.patient),
            author = render_author(&self.author, &author_time),
            custodian = render_custodian(&self.custodian),
            sc = SECTION_CODE,
            body = body,
        )
    }

    /// Build the `<NZePSMessage>` (WFScript + per-item WFItems) using `codec` to encode each item's
    /// CDA — [`crate::codec::SandboxCodec`] passes it through; the real codec encrypts (Phase C).
    pub fn to_nzeps_message(&self, codec: &dyn EpsPayloadCodec) -> EpsResult<String> {
        let mut wf_items = String::from("<WFItems>");
        for item in &self.items {
            let encoded = codec.encode_item(&self.render_item(item))?;
            wf_items.push_str(&format!(
                "<WFItem sequence=\"{}\"><![CDATA[{}]]></WFItem>",
                item.sequence, encoded
            ));
        }
        wf_items.push_str("</WFItems>");

        let original = self.original_scid.as_deref().unwrap_or("");
        let function = match self.function_type {
            FunctionType::Create => "Create",
            FunctionType::Update => "Update",
        };
        Ok(format!(
            concat!(
                "<NZePSMessage><WFScript>",
                "<SCID>{scid}</SCID>",
                "<OriginalSCID>{orig}</OriginalSCID>",
                "<FunctionType>{func}</FunctionType>",
                "<SourceType>prescriber</SourceType>",
                "</WFScript>{items}</NZePSMessage>",
            ),
            scid = xesc(&self.scid),
            orig = xesc(original),
            func = function,
            items = wf_items,
        ))
    }
}

/// Wrap an `<NZePSMessage>` payload in the `<HIEMessage>` transport envelope. `conversation_id` and
/// `creation_time` are caller-supplied for deterministic/snapshot output. Receiver is always the HIE
/// broker (`00000`); `sender_org` is the HPI facility / EDI org, `child_org` the sub-org.
pub fn build_hie_message(
    nzeps_message: &str,
    sender_org: &str,
    child_org: &str,
    conversation_id: &str,
    creation_time: OffsetDateTime,
    message_type: &str,
) -> String {
    let created = fmt_odt(creation_time, Dt::Iso);
    format!(
        concat!(
            "<HIEMessage>",
            "<Header>",
            "<ConversationID>{cid}</ConversationID>",
            "<CreationTime>{ct}</CreationTime>",
            "<MessageType>{mt}</MessageType>",
            "<Receiver><OrganisationID>{broker}</OrganisationID></Receiver>",
            "<Sender><OrganisationID>{so}</OrganisationID><ChildOrganisationID>{co}</ChildOrganisationID></Sender>",
            "</Header>",
            "<Payload>{payload}</Payload>",
            "</HIEMessage>",
        ),
        cid = xesc(conversation_id),
        ct = created,
        mt = xesc(message_type),
        broker = HIE_RECEIVER_BROKER,
        so = xesc(sender_org),
        co = xesc(child_org),
        payload = nzeps_message,
    )
}

// --- element renderers ---

fn render_record_target(p: &CdaPatient) -> String {
    format!(
        concat!(
            "<recordTarget><patientRole>",
            "<id root=\"{oid}\" extension=\"{nhi}\"/>",
            "<patient>",
            "<name><family>{fam}</family><given>{giv}</given></name>",
            "<administrativeGenderCode code=\"{gen}\" codeSystem=\"{goid}\"/>",
            "<birthTime value=\"{dob}\"/>",
            "</patient></patientRole></recordTarget>",
        ),
        oid = NHI_OID,
        nhi = xesc(&p.nhi),
        fam = xesc(&p.family),
        giv = xesc(&p.given),
        gen = xesc(&p.gender),
        goid = GENDER_OID,
        dob = fmt_date(p.dob),
    )
}

fn render_author(a: &CdaPrescriber, time_value: &str) -> String {
    format!(
        concat!(
            "<author><time value=\"{t}\"/>",
            "<assignedAuthor>",
            "<id root=\"{oid}\" extension=\"{cpn}\"/>",
            "<assignedPerson><name><family>{fam}</family><given>{giv}</given></name></assignedPerson>",
            "</assignedAuthor></author>",
        ),
        t = time_value,
        oid = HPI_PERSON_OID,
        cpn = xesc(&a.hpi_cpn),
        fam = xesc(&a.family),
        giv = xesc(&a.given),
    )
}

fn render_custodian(c: &CdaFacility) -> String {
    format!(
        concat!(
            "<custodian><assignedCustodian><representedCustodianOrganization>",
            "<id root=\"{oid}\" extension=\"{fac}\"/>",
            "<name>{name}</name>",
            "</representedCustodianOrganization></assignedCustodian></custodian>",
        ),
        oid = HPI_FACILITY_OID,
        fac = xesc(&c.hpi_facility),
        name = xesc(&c.name),
    )
}

fn render_item_entry(it: &CdaItem) -> String {
    let dose = match (it.dose_quantity, it.dose_unit.as_deref()) {
        (Some(v), Some(u)) => format!("<doseQuantity value=\"{v}\" unit=\"{}\"/>", xesc(u)),
        (Some(v), None) => format!("<doseQuantity value=\"{v}\"/>"),
        _ => String::new(),
    };
    let sig = match it.sig.as_deref() {
        Some(s) if !s.is_empty() => format!("<text>{}</text>", xesc(s)),
        _ => String::new(),
    };
    let supply = match (it.supply_quantity, it.supply_unit.as_deref()) {
        (Some(v), Some(u)) => format!(
            "<entryRelationship typeCode=\"COMP\"><supply classCode=\"SPLY\" moodCode=\"RQO\"><quantity value=\"{v}\" unit=\"{}\"/></supply></entryRelationship>",
            xesc(u)
        ),
        (Some(v), None) => format!(
            "<entryRelationship typeCode=\"COMP\"><supply classCode=\"SPLY\" moodCode=\"RQO\"><quantity value=\"{v}\"/></supply></entryRelationship>"
        ),
        _ => String::new(),
    };
    format!(
        concat!(
            "<entry><substanceAdministration classCode=\"SBADM\" moodCode=\"RQO\">",
            "<consumable><manufacturedProduct><manufacturedMaterial>",
            "<code code=\"{code}\" codeSystem=\"{sys}\" displayName=\"{name}\"/>",
            "</manufacturedMaterial></manufacturedProduct></consumable>",
            "{dose}{sig}{supply}",
            "</substanceAdministration></entry>",
        ),
        code = xesc(&it.drug_code),
        sys = xesc(&it.drug_system_oid),
        name = xesc(&it.drug_name),
        dose = dose,
        sig = sig,
        supply = supply,
    )
}

// --- helpers ---

/// XML-escape text/attribute content.
fn xesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

enum Dt {
    /// `yyyyMMddHHmmss` — the legacy `effectiveTime`/author-time HL7 TS format.
    Second,
    /// ISO-8601 with offset — the HIE `CreationTime` format.
    Iso,
}

fn fmt_odt(odt: OffsetDateTime, kind: Dt) -> String {
    match kind {
        Dt::Second => odt
            .format(format_description!(
                "[year][month][day][hour][minute][second]"
            ))
            .unwrap_or_default(),
        Dt::Iso => odt
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default(),
    }
}

fn fmt_date(d: Date) -> String {
    d.format(format_description!("[year][month][day]"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::SandboxCodec;
    use time::macros::{date, datetime};

    fn sample_doc() -> PrescriptionDocument {
        PrescriptionDocument {
            id: "11111111-1111-1111-1111-111111111111".into(),
            scid: "F39023G1001BCDFGHJKMNP0".into(),
            original_scid: None,
            version_number: 1,
            document_date: datetime!(2026-11-01 09:30:00 UTC),
            function_type: FunctionType::Create,
            patient: CdaPatient {
                nhi: "ZAC5361".into(),
                family: "Ngata".into(),
                given: "Hine".into(),
                gender: "F".into(),
                dob: date!(1980 - 03 - 12),
            },
            author: CdaPrescriber {
                hpi_cpn: "99ZZZZ".into(),
                family: "Smith".into(),
                given: "Jo".into(),
            },
            custodian: CdaFacility {
                hpi_facility: "F39023-G".into(),
                name: "Karo Medical".into(),
            },
            items: vec![CdaItem {
                sequence: 1,
                drug_code: "80146002".into(),
                drug_system_oid: "2.16.840.1.113883.6.96".into(),
                drug_name: "Amoxicillin 500 mg capsule".into(),
                dose_quantity: Some(1.0),
                dose_unit: Some("cap".into()),
                sig: Some("One capsule three times daily".into()),
                supply_quantity: Some(21.0),
                supply_unit: Some("cap".into()),
            }],
        }
    }

    #[test]
    fn cda_has_the_fixed_header_oids_and_codes() {
        let xml = sample_doc().to_cda_xml();
        assert!(xml.starts_with("<ClinicalDocument xmlns=\"urn:hl7-org:v3\""));
        assert!(
            xml.contains("<typeId root=\"2.16.840.1.113883.1.3\" extension=\"POCD_HD000040\"/>")
        );
        assert!(xml.contains("<templateId root=\"2.16.840.1.113883.2.18.7.5\"/>"));
        assert!(xml.contains("<templateId root=\"2.16.840.1.113883.2.18.7.12\"/>"));
        assert!(xml.contains("code=\"29305-0\""));
        assert!(xml.contains(
            "<setId root=\"2.16.840.1.113883.2.18.36\" extension=\"F39023G1001BCDFGHJKMNP0\"/>"
        ));
        assert!(xml.contains("code=\"10160-0\""));
    }

    #[test]
    fn cda_carries_patient_prescriber_facility_with_correct_oids() {
        let xml = sample_doc().to_cda_xml();
        assert!(xml.contains("<id root=\"2.16.840.1.113883.2.18.2\" extension=\"ZAC5361\"/>"));
        assert!(xml.contains("code=\"F\" codeSystem=\"2.16.840.1.113883.5.1\""));
        assert!(xml.contains("<birthTime value=\"19800312\"/>"));
        assert!(xml.contains("<id root=\"2.16.840.1.113883.2.18.3.1\" extension=\"99ZZZZ\"/>"));
        assert!(xml.contains("<id root=\"2.16.840.1.113883.2.18.3.2\" extension=\"F39023-G\"/>"));
        assert!(xml.contains("<effectiveTime value=\"20261101093000\"/>"));
    }

    #[test]
    fn cda_item_renders_drug_dose_and_supply() {
        let xml = sample_doc().to_cda_xml();
        assert!(xml.contains("<code code=\"80146002\" codeSystem=\"2.16.840.1.113883.6.96\" displayName=\"Amoxicillin 500 mg capsule\"/>"));
        assert!(xml.contains("<doseQuantity value=\"1\" unit=\"cap\"/>"));
        assert!(xml.contains(
            "<supply classCode=\"SPLY\" moodCode=\"RQO\"><quantity value=\"21\" unit=\"cap\"/>"
        ));
        assert!(xml.contains("<text>One capsule three times daily</text>"));
    }

    #[test]
    fn nzeps_message_wraps_each_item_and_uses_per_item_scid() {
        let msg = sample_doc()
            .to_nzeps_message(&SandboxCodec)
            .expect("encode");
        assert!(msg.starts_with("<NZePSMessage><WFScript>"));
        assert!(msg.contains("<SCID>F39023G1001BCDFGHJKMNP0</SCID>"));
        assert!(msg.contains("<FunctionType>Create</FunctionType>"));
        assert!(msg.contains("<WFItem sequence=\"1\"><![CDATA["));
        // Sandbox codec is pass-through, so the per-item CDA (with the -1 suffix SCID) is visible.
        assert!(msg.contains("extension=\"F39023G1001BCDFGHJKMNP0-1\""));
    }

    #[test]
    fn hie_envelope_targets_the_broker_and_carries_the_payload() {
        let nzeps = sample_doc()
            .to_nzeps_message(&SandboxCodec)
            .expect("encode");
        let hie = build_hie_message(
            &nzeps,
            "F39023-G",
            "",
            "22222222-2222-2222-2222-222222222222",
            datetime!(2026-11-01 09:30:00 UTC),
            "HIE001",
        );
        assert!(hie.contains("<Receiver><OrganisationID>00000</OrganisationID></Receiver>"));
        assert!(hie.contains("<Sender><OrganisationID>F39023-G</OrganisationID>"));
        assert!(hie.contains("<MessageType>HIE001</MessageType>"));
        assert!(hie.contains("<Payload><NZePSMessage>"));
    }

    #[test]
    fn xml_escaping_is_applied() {
        let mut doc = sample_doc();
        doc.custodian.name = "A & B <Clinic>".into();
        let xml = doc.to_cda_xml();
        assert!(xml.contains("<name>A &amp; B &lt;Clinic&gt;</name>"));
    }
}

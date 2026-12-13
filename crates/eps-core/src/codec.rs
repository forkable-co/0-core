//! # EpsPayloadCodec — the per-item payload seam
//!
//! In the legacy, each prescription item's CDA is (optionally gzipped then) **AES-128-CBC encrypted
//! with a single hard-coded 16-byte key used as both key and IV** (`GP2GPzENCRYPTION`,
//! `SimplMessageCodec.CDA_Builder`), base64-ed, and placed in a `<![CDATA[]]>` inside `<WFItems>`.
//! That is the scheme the national broker accepts — a *finding*, not a defect that blocks the
//! implementation — but the key must live in **config**, never a const.
//!
//! This trait is the seam. Phase A ships [`SandboxCodec`] (pass-through, no crypto) so the SCID/CDA/
//! envelope build is exercised offline and in CI; the conformant codec (gzip? + AES-CBC + base64,
//! key from config) drops in behind this same trait in Phase C.

use crate::EpsResult;

/// Encodes/decodes the per-item CDA payload carried inside the `<WFItems>` CDATA.
pub trait EpsPayloadCodec: Send + Sync {
    /// Encode a per-item CDA XML string into the wire payload (outbound).
    fn encode_item(&self, cda_xml: &str) -> EpsResult<String>;
    /// Decode a wire payload back to CDA XML (inbound).
    fn decode_item(&self, payload: &str) -> EpsResult<String>;
}

/// Pass-through codec: no compression, no encryption. For dev/CI/Phase-A only — it does **not**
/// produce broker-acceptable payloads and must never be used against a live NZePS mailbox.
#[derive(Clone, Copy, Debug, Default)]
pub struct SandboxCodec;

impl EpsPayloadCodec for SandboxCodec {
    fn encode_item(&self, cda_xml: &str) -> EpsResult<String> {
        Ok(cda_xml.to_string())
    }

    fn decode_item(&self, payload: &str) -> EpsResult<String> {
        Ok(payload.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_round_trips_unchanged() {
        let codec = SandboxCodec;
        let cda = "<ClinicalDocument/>";
        let encoded = codec.encode_item(cda).expect("encode");
        assert_eq!(encoded, cda);
        assert_eq!(codec.decode_item(&encoded).expect("decode"), cda);
    }
}

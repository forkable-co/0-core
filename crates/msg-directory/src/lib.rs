//! `msg-directory` — the identity-binding plane (see `docs/design.md` §3).
//!
//! Answers "does this public key really belong to this clinic (HPI facility)?" — the slow,
//! security-critical half of discovery. The fast half (where is that key reachable *now*) is
//! iroh's job, not ours.
//!
//! Design properties this crate enforces:
//! - **Bindings are signed, cacheable records**; the directory is a trust source, never on
//!   the delivery path. Resolution is local and works offline.
//! - **Org key, not device key** — a [`BindingRecord`] binds an HPI facility to one *org*
//!   signing key (ed25519); device/endpoint keys (the seal bundle, the iroh node) are delegated
//!   under it (delegations live elsewhere).
//! - **Key rotation follows a chain** — a new record carries the new org key's own signature
//!   **and** a signature by the previous org key authorising the change, so a rotation is
//!   accepted without re-enrolment ([`RotationOutcome::Rotated`]).
//! - **Pin-on-first-use** — once seen, a key change for a facility that does not chain from the
//!   pinned key is a loud [`RotationOutcome::Conflict`], never a silent swap, so a compromised
//!   directory cannot substitute a key undetected ([`PinStore`]).
//!
//! Signatures are real ed25519 ([`Ed25519Verifier`]). A key-transparency inclusion proof
//! ([`BindingRecord::transparency_proof`]) is carried but not yet verified — that is where a KT
//! log / sector authority slots in on top of the signed + pinned trust implemented here.

use ed25519_dalek::{Signature, Signer, VerifyingKey};
use msg_core::PublicKey;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Domain separator mixed into the bytes an org key signs, so a binding signature can never be
/// replayed as a signature over anything else.
const SIGN_DOMAIN: &[u8] = b"msg/directory/binding/1";

/// Domain separator for a delegation: an org key signing a subject key (a device/seal identity)
/// to say "this key acts for me". Distinct from [`SIGN_DOMAIN`] so the two can never be confused.
const DELEGATION_DOMAIN: &[u8] = b"msg/directory/delegation/1";

// Re-exported so an embedder (msg-client) holds an org identity and verifies records without a
// direct `ed25519-dalek` dependency.
pub use ed25519_dalek::SigningKey;

/// An HPI facility identifier, e.g. `"FAC-1234"`. The anchor we bind keys to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hpi(pub String);

/// A signed binding of an HPI facility to its current org public key. Distributed as a set that
/// peers bulk-sync a regional slice of and cache locally.
///
/// `org_sig` is always the `org_pubkey`'s own signature over the record's [canonical
/// bytes](BindingRecord::canonical_bytes) — proof the signer controls the key it claims. When the
/// record is a rotation (`prev_key` is `Some`), `prev_sig` is the *previous* org key's signature
/// over the same bytes — proof the holder of the old key authorised the new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingRecord {
    pub hpi: Hpi,
    /// The org signing key (ed25519) this record binds the facility to.
    pub org_pubkey: PublicKey,
    /// Unix seconds this binding takes effect.
    pub valid_from: u64,
    /// The previous org key, if this record is a rotation.
    pub prev_key: Option<PublicKey>,
    /// Signature by `org_pubkey` over [`canonical_bytes`](Self::canonical_bytes).
    pub org_sig: Vec<u8>,
    /// Signature by `prev_key` authorising the rotation (present iff `prev_key` is `Some`).
    pub prev_sig: Option<Vec<u8>>,
    /// Inclusion proof in the key-transparency log, if present. Carried, not yet verified.
    pub transparency_proof: Option<Vec<u8>>,
}

impl BindingRecord {
    /// The bytes an org key signs: domain separator ‖ length-prefixed HPI ‖ org key ‖ valid_from
    /// ‖ optional prev key. Excludes the signatures and the KT proof. Unambiguous (the HPI is
    /// length-prefixed), so two different records can never share signing bytes.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let hpi = self.hpi.0.as_bytes();
        let mut out = Vec::with_capacity(SIGN_DOMAIN.len() + 4 + hpi.len() + 32 + 8 + 1 + 32);
        out.extend_from_slice(SIGN_DOMAIN);
        out.extend_from_slice(&(hpi.len() as u32).to_le_bytes());
        out.extend_from_slice(hpi);
        out.extend_from_slice(&self.org_pubkey.0);
        out.extend_from_slice(&self.valid_from.to_le_bytes());
        match &self.prev_key {
            Some(prev) => {
                out.push(1);
                out.extend_from_slice(&prev.0);
            }
            None => out.push(0),
        }
        out
    }

    /// Build a genesis (first-enrolment) record, self-signed by the org key.
    #[must_use]
    pub fn genesis(org: &SigningKey, hpi: Hpi, valid_from: u64) -> Self {
        let mut record = Self {
            hpi,
            org_pubkey: PublicKey(org.verifying_key().to_bytes()),
            valid_from,
            prev_key: None,
            org_sig: Vec::new(),
            prev_sig: None,
            transparency_proof: None,
        };
        record.org_sig = org.sign(&record.canonical_bytes()).to_bytes().to_vec();
        record
    }

    /// Build a rotation record: the new org key signs it, and the previous org key co-signs to
    /// authorise the change. A verifier accepts the rotation only if both signatures check out
    /// and `prev` matches what the recipient has pinned.
    #[must_use]
    pub fn rotation(
        new_org: &SigningKey,
        prev_org: &SigningKey,
        hpi: Hpi,
        valid_from: u64,
    ) -> Self {
        let mut record = Self {
            hpi,
            org_pubkey: PublicKey(new_org.verifying_key().to_bytes()),
            valid_from,
            prev_key: Some(PublicKey(prev_org.verifying_key().to_bytes())),
            org_sig: Vec::new(),
            prev_sig: None,
            transparency_proof: None,
        };
        let msg = record.canonical_bytes();
        record.org_sig = new_org.sign(&msg).to_bytes().to_vec();
        record.prev_sig = Some(prev_org.sign(&msg).to_bytes().to_vec());
        record
    }
}

/// Trust-check errors.
#[derive(Debug, thiserror::Error)]
pub enum TrustError {
    #[error("org signature did not verify")]
    BadSignature,
    #[error("rotation missing or not signed under the previous org key")]
    BadRotation,
    #[error("delegation did not verify under the org key")]
    BadDelegation,
    #[error("delivery receipt did not verify under the recipient's org key")]
    BadReceipt,
}

/// Sign a `subject` key under an org key: a delegation saying "this device/seal key acts for me".
/// The sender verifies this (via [`verify_delegation`]) to accept a peer card's seal bundle as
/// belonging to the pinned org identity, so the seal key can rotate freely under a stable org key.
#[must_use]
pub fn delegate(org: &SigningKey, subject: &[u8; 32]) -> Vec<u8> {
    org.sign(&delegation_bytes(subject)).to_bytes().to_vec()
}

/// Verify a delegation of `subject` under `org_pubkey`.
pub fn verify_delegation(
    org_pubkey: &PublicKey,
    subject: &[u8; 32],
    sig: &[u8],
) -> Result<(), TrustError> {
    verify_sig(org_pubkey, sig, &delegation_bytes(subject)).map_err(|()| TrustError::BadDelegation)
}

fn delegation_bytes(subject: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DELEGATION_DOMAIN.len() + 32);
    out.extend_from_slice(DELEGATION_DOMAIN);
    out.extend_from_slice(subject);
    out
}

/// Domain separator for a delivery receipt — the recipient's signature over `(message_id, code)`.
const RECEIPT_DOMAIN: &[u8] = b"msg/receipt/1";

/// Sign a delivery receipt for `message_id` + `code` under the recipient's org key. The sender
/// keeps the result as non-repudiable proof the recipient acknowledged the message.
#[must_use]
pub fn sign_receipt(org: &SigningKey, message_id: &[u8; 32], code: u8) -> Vec<u8> {
    org.sign(&receipt_bytes(message_id, code))
        .to_bytes()
        .to_vec()
}

/// Verify a delivery receipt against the org key expected to have signed it.
pub fn verify_receipt(
    org_pubkey: &PublicKey,
    message_id: &[u8; 32],
    code: u8,
    sig: &[u8],
) -> Result<(), TrustError> {
    verify_sig(org_pubkey, sig, &receipt_bytes(message_id, code))
        .map_err(|()| TrustError::BadReceipt)
}

fn receipt_bytes(message_id: &[u8; 32], code: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(RECEIPT_DOMAIN.len() + 32 + 1);
    out.extend_from_slice(RECEIPT_DOMAIN);
    out.extend_from_slice(message_id);
    out.push(code);
    out
}

/// Verifies the signatures on a [`BindingRecord`]. [`Ed25519Verifier`] is the real impl.
pub trait Verifier {
    fn verify(&self, record: &BindingRecord) -> Result<(), TrustError>;
}

/// The real verifier: ed25519 over the record's canonical bytes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ed25519Verifier;

impl Verifier for Ed25519Verifier {
    fn verify(&self, record: &BindingRecord) -> Result<(), TrustError> {
        let msg = record.canonical_bytes();
        verify_sig(&record.org_pubkey, &record.org_sig, &msg)
            .map_err(|()| TrustError::BadSignature)?;
        match (&record.prev_key, &record.prev_sig) {
            (Some(prev), Some(sig)) => {
                verify_sig(prev, sig, &msg).map_err(|()| TrustError::BadRotation)?;
            }
            // A rotation with no authorisation from the previous key is not a rotation.
            (Some(_), None) => return Err(TrustError::BadRotation),
            (None, _) => {}
        }
        Ok(())
    }
}

/// Verify one ed25519 signature; `Err(())` on any malformed key/signature or a failed check.
fn verify_sig(key: &PublicKey, sig: &[u8], msg: &[u8]) -> Result<(), ()> {
    let verifying = VerifyingKey::from_bytes(&key.0).map_err(|_| ())?;
    let sig_bytes: [u8; 64] = sig.try_into().map_err(|_| ())?;
    verifying
        .verify_strict(msg, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| ())
}

/// Outcome of accepting a record against what we already knew for a facility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationOutcome {
    /// First time we've seen this facility — pinned.
    Genesis,
    /// A valid rotation from the pinned key — pin updated.
    Rotated,
    /// Same key we already had — no change.
    Unchanged,
    /// Key changed but the rotation did NOT chain from the pinned key. **Do not trust.**
    /// Surface loudly (pin-on-first-use defence against directory equivocation).
    Conflict,
}

/// Per-facility pinned key, remembered across sessions (persist this alongside the cache).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PinStore {
    pinned: HashMap<String, PublicKey>,
}

impl PinStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The key currently pinned for a facility, if any.
    #[must_use]
    pub fn pinned(&self, hpi: &Hpi) -> Option<PublicKey> {
        self.pinned.get(&hpi.0).copied()
    }

    /// Reconcile a verified `record` against the pin. Caller MUST have verified the signatures
    /// first (via a [`Verifier`]); this decides the *pin-on-first-use* question. `rotation_chains`
    /// is `true` only when the record's `prev_key` equals the currently pinned key.
    pub fn reconcile(&mut self, record: &BindingRecord, rotation_chains: bool) -> RotationOutcome {
        self.reconcile_key(&record.hpi, record.org_pubkey, rotation_chains)
    }

    /// Pin-on-first-use against a bare org key — the resolved recipient identity, without a full
    /// signed [`BindingRecord`]. The sender uses this when it has only a peer-card identity to
    /// gate (no rotation proof in that mode, so `rotation_chains` is `false` and any key change
    /// for a known facility is a [`RotationOutcome::Conflict`]); [`reconcile`](Self::reconcile)
    /// via [`Directory::accept`] is the full-record path that can prove a rotation.
    pub fn reconcile_key(
        &mut self,
        hpi: &Hpi,
        org_key: PublicKey,
        rotation_chains: bool,
    ) -> RotationOutcome {
        match self.pinned.get(&hpi.0).copied() {
            None => {
                self.pinned.insert(hpi.0.clone(), org_key);
                RotationOutcome::Genesis
            }
            Some(current) if current == org_key => RotationOutcome::Unchanged,
            Some(_) if rotation_chains => {
                self.pinned.insert(hpi.0.clone(), org_key);
                RotationOutcome::Rotated
            }
            Some(_) => RotationOutcome::Conflict,
        }
    }
}

/// A locally-cached, bulk-synced slice of the directory. Resolution never phones home — a
/// per-recipient remote lookup would leak the referral graph (see `docs/design.md` §3).
#[derive(Debug, Default)]
pub struct Directory {
    records: HashMap<String, BindingRecord>,
}

impl Directory {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert/replace the record for a facility, bypassing trust checks. Prefer
    /// [`accept`](Self::accept), which verifies signatures and reconciles against the pin.
    pub fn upsert(&mut self, record: BindingRecord) {
        self.records.insert(record.hpi.0.clone(), record);
    }

    /// Accept one synced record: verify its signatures, reconcile it against the pin, and cache
    /// it unless it is a [`RotationOutcome::Conflict`] (an unchained key change we refuse to
    /// trust). A rotation "chains" when its `prev_key` equals the pinned key — the verifier has
    /// already proven the previous key authorised it — so it advances the pin to the new key.
    pub fn accept(
        &mut self,
        record: BindingRecord,
        verifier: &impl Verifier,
        pins: &mut PinStore,
    ) -> Result<RotationOutcome, TrustError> {
        verifier.verify(&record)?;
        let chains = matches!(
            (record.prev_key, pins.pinned(&record.hpi)),
            (Some(prev), Some(pinned)) if prev == pinned
        );
        let outcome = pins.reconcile(&record, chains);
        if outcome != RotationOutcome::Conflict {
            self.upsert(record);
        }
        Ok(outcome)
    }

    /// Bulk-sync a slice of records. Each is accepted independently; the outcome (or trust error)
    /// is returned per facility so a caller can surface conflicts without aborting the sync.
    pub fn sync(
        &mut self,
        records: impl IntoIterator<Item = BindingRecord>,
        verifier: &impl Verifier,
        pins: &mut PinStore,
    ) -> Vec<(Hpi, Result<RotationOutcome, TrustError>)> {
        records
            .into_iter()
            .map(|record| {
                let hpi = record.hpi.clone();
                (hpi, self.accept(record, verifier, pins))
            })
            .collect()
    }

    /// Resolve a facility to its current binding, locally.
    #[must_use]
    pub fn resolve(&self, hpi: &Hpi) -> Option<&BindingRecord> {
        self.records.get(&hpi.0)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    #[test]
    fn pin_on_first_use_then_detects_rotation_and_conflict() {
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-1".into());

        // First sighting pins the key (pin-only mode — bare key, no rotation proof).
        assert_eq!(
            pins.reconcile_key(&fac, PublicKey([1; 32]), false),
            RotationOutcome::Genesis
        );
        assert_eq!(pins.pinned(&fac), Some(PublicKey([1; 32])));
        // Same key again: no change.
        assert_eq!(
            pins.reconcile_key(&fac, PublicKey([1; 32]), false),
            RotationOutcome::Unchanged
        );
        // A changed key with no proven chain is a conflict, pin unchanged.
        assert_eq!(
            pins.reconcile_key(&fac, PublicKey([9; 32]), false),
            RotationOutcome::Conflict
        );
        assert_eq!(pins.pinned(&fac), Some(PublicKey([1; 32])));
    }

    #[test]
    fn signed_genesis_then_valid_rotation_advances_the_pin() {
        let mut dir = Directory::new();
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-7".into());

        let org_v1 = signing_key(1);
        let org_v2 = signing_key(2);

        // Genesis: self-signed, pins the facility.
        let genesis = BindingRecord::genesis(&org_v1, fac.clone(), 1000);
        assert_eq!(
            dir.accept(genesis, &Ed25519Verifier, &mut pins).ok(),
            Some(RotationOutcome::Genesis)
        );
        assert_eq!(
            pins.pinned(&fac),
            Some(PublicKey(org_v1.verifying_key().to_bytes()))
        );

        // A valid rotation (new key signs; old key co-signs; prev == pinned) advances the pin.
        let rotation = BindingRecord::rotation(&org_v2, &org_v1, fac.clone(), 2000);
        assert_eq!(
            dir.accept(rotation, &Ed25519Verifier, &mut pins).ok(),
            Some(RotationOutcome::Rotated)
        );
        assert_eq!(
            pins.pinned(&fac),
            Some(PublicKey(org_v2.verifying_key().to_bytes()))
        );
        assert_eq!(
            dir.resolve(&fac).map(|r| r.org_pubkey),
            Some(PublicKey(org_v2.verifying_key().to_bytes()))
        );
    }

    #[test]
    fn rotation_without_valid_previous_authorisation_is_rejected() {
        let mut dir = Directory::new();
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-8".into());
        let (org_v1, org_v2) = (signing_key(1), signing_key(2));
        dir.accept(
            BindingRecord::genesis(&org_v1, fac.clone(), 1),
            &Ed25519Verifier,
            &mut pins,
        )
        .ok();

        // A rotation whose previous-key authorisation is corrupt fails verification.
        let mut tampered = BindingRecord::rotation(&org_v2, &org_v1, fac.clone(), 2);
        if let Some(sig) = tampered.prev_sig.as_mut()
            && let Some(byte) = sig.first_mut()
        {
            *byte ^= 0xff;
        }
        assert!(matches!(
            dir.accept(tampered, &Ed25519Verifier, &mut pins),
            Err(TrustError::BadRotation)
        ));

        // A rotation with no previous-key authorisation at all is not a rotation.
        let mut unsigned = BindingRecord::rotation(&org_v2, &org_v1, fac.clone(), 3);
        unsigned.prev_sig = None;
        assert!(matches!(
            dir.accept(unsigned, &Ed25519Verifier, &mut pins),
            Err(TrustError::BadRotation)
        ));

        assert_eq!(
            pins.pinned(&fac),
            Some(PublicKey(org_v1.verifying_key().to_bytes())),
            "pin unchanged"
        );
    }

    #[test]
    fn well_signed_rotation_from_an_unpinned_key_is_a_conflict() {
        let mut dir = Directory::new();
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-8b".into());
        let (org_v1, impostor_new, impostor_prev) =
            (signing_key(1), signing_key(2), signing_key(3));
        dir.accept(
            BindingRecord::genesis(&org_v1, fac.clone(), 1),
            &Ed25519Verifier,
            &mut pins,
        )
        .ok();

        // A self-consistent rotation (new signs, "prev" co-signs) but whose prev_key is a key we
        // never pinned: it verifies, yet does not chain from our pin — equivocation, so Conflict.
        let forged = BindingRecord::rotation(&impostor_new, &impostor_prev, fac.clone(), 2);
        assert_eq!(
            dir.accept(forged, &Ed25519Verifier, &mut pins).ok(),
            Some(RotationOutcome::Conflict)
        );
        assert_eq!(
            pins.pinned(&fac),
            Some(PublicKey(org_v1.verifying_key().to_bytes())),
            "pin held"
        );
    }

    #[test]
    fn genesis_claiming_a_known_facility_is_a_conflict_not_a_swap() {
        let mut dir = Directory::new();
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-9".into());
        let (org_v1, attacker) = (signing_key(1), signing_key(42));

        dir.accept(
            BindingRecord::genesis(&org_v1, fac.clone(), 1),
            &Ed25519Verifier,
            &mut pins,
        )
        .ok();

        // A well-signed genesis for a *different* key on a facility we already pinned does not
        // chain (no prev) — pin-on-first-use flags it as a conflict rather than silently swapping.
        let swap = BindingRecord::genesis(&attacker, fac.clone(), 2);
        assert_eq!(
            dir.accept(swap, &Ed25519Verifier, &mut pins).ok(),
            Some(RotationOutcome::Conflict)
        );
        assert_eq!(
            pins.pinned(&fac),
            Some(PublicKey(org_v1.verifying_key().to_bytes())),
            "pin held against the swap"
        );
    }

    #[test]
    fn tampered_signature_is_rejected() {
        let mut dir = Directory::new();
        let mut pins = PinStore::new();
        let fac = Hpi("FAC-X".into());
        let mut record = BindingRecord::genesis(&signing_key(1), fac, 1);
        if let Some(byte) = record.org_sig.first_mut() {
            *byte ^= 0xff;
        }
        assert!(matches!(
            dir.accept(record, &Ed25519Verifier, &mut pins),
            Err(TrustError::BadSignature)
        ));
    }
}

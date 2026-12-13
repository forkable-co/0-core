//! The tamper-evidence core: each ledger entry is hashed over the previous entry's hash plus a
//! canonical encoding of its own fields (a hash chain), and signed with an Ed25519 key. Any edit to
//! a historical entry breaks the chain from that point; the signature binds each entry to the
//! issuing authority. Pure given a signing key — verification needs only the public key.
//!
//! This crate holds the construction-from-seed and sign/verify operations only. Sourcing the seed
//! (an env var, a KMS) and the fail-closed policy around it live in a consuming app's adapter — a
//! per-process ephemeral key would make entries unverifiable after restart, so the adapter must
//! supply a stable 32-byte seed.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

/// The hash recorded as the predecessor of the very first entry.
pub const GENESIS: &str = "genesis";

/// Fields that go into an entry's hash — the canonical, order-fixed encoding. Changing any of these
/// after the fact changes the hash and breaks the chain.
pub struct HashInput<'a> {
    pub action: &'a str,
    pub patient_id: &'a str,
    pub grant_id: &'a str,
    pub grantee: &'a str,
    pub grant_type: &'a str,
    pub scopes: &'a [String],
    pub expires_at: Option<&'a str>,
    pub created_at: &'a str,
}

/// Compute `entry_hash = SHA256(prev_hash || canonical(entry))`, hex-encoded.
pub fn entry_hash(prev_hash: &str, input: &HashInput<'_>) -> String {
    let mut h = Sha256::new();
    h.update(prev_hash.as_bytes());
    h.update(b"\x1f"); // unit separator between prev and body
    for field in [
        input.action,
        input.patient_id,
        input.grant_id,
        input.grantee,
        input.grant_type,
    ] {
        h.update(field.as_bytes());
        h.update(b"\x1f");
    }
    // scopes are order-sensitive in the canonical form; the caller sorts before building.
    for s in input.scopes {
        h.update(s.as_bytes());
        h.update(b"\x1e");
    }
    h.update(input.expires_at.unwrap_or("").as_bytes());
    h.update(b"\x1f");
    h.update(input.created_at.as_bytes());
    hex::encode(h.finalize())
}

/// Holds the Ed25519 key used to sign new entries and verify any entry.
pub struct Signer256 {
    key: SigningKey,
}

impl Signer256 {
    /// Build from a 32-byte seed. The adapter sources this seed (env / KMS) under its own
    /// fail-closed policy; the consent ledger is the signed source of truth for data-access
    /// authorization, so the seed must be stable and never guessable.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(seed),
        }
    }

    /// Public key, hex-encoded — publishable so anyone can verify the ledger.
    pub fn public_key_hex(&self) -> String {
        hex::encode(self.key.verifying_key().to_bytes())
    }

    /// Sign an entry hash, returning the hex signature.
    pub fn sign_hex(&self, entry_hash: &str) -> String {
        let sig = self.key.sign(entry_hash.as_bytes());
        hex::encode(sig.to_bytes())
    }

    /// Verify a hex signature over an entry hash against this key.
    pub fn verify_hex(&self, entry_hash: &str, signature_hex: &str) -> bool {
        verify_with(&self.key.verifying_key(), entry_hash, signature_hex)
    }
}

/// Verify a signature against an explicit public key (hex).
pub fn verify_with(key: &VerifyingKey, entry_hash: &str, signature_hex: &str) -> bool {
    let Ok(bytes) = hex::decode(signature_hex) else {
        return false;
    };
    let Ok(arr) = <[u8; 64]>::try_from(bytes.as_slice()) else {
        return false;
    };
    let sig = Signature::from_bytes(&arr);
    key.verify(entry_hash.as_bytes(), &sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(created: &'a str, scopes: &'a [String]) -> HashInput<'a> {
        HashInput {
            action: "grant",
            patient_id: "p1",
            grant_id: "g1",
            grantee: "dr-smith",
            grant_type: "care_relationship",
            scopes,
            expires_at: None,
            created_at: created,
        }
    }

    #[test]
    fn hash_changes_when_any_field_changes() {
        let scopes = vec!["clinical.read".to_string()];
        let a = entry_hash(GENESIS, &input("2026-01-01T00:00:00Z", &scopes));
        let b = entry_hash(GENESIS, &input("2026-01-02T00:00:00Z", &scopes)); // different time
        let scopes2 = vec!["clinical.write".to_string()];
        let c = entry_hash(GENESIS, &input("2026-01-01T00:00:00Z", &scopes2)); // different scope
        assert_ne!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn chain_links_to_prev() {
        let scopes = vec!["clinical.read".to_string()];
        let first = entry_hash(GENESIS, &input("2026-01-01T00:00:00Z", &scopes));
        let second_on_first = entry_hash(&first, &input("2026-01-02T00:00:00Z", &scopes));
        let second_on_genesis = entry_hash(GENESIS, &input("2026-01-02T00:00:00Z", &scopes));
        // The same entry hashes differently depending on its predecessor → tamper-evident ordering.
        assert_ne!(second_on_first, second_on_genesis);
    }

    #[test]
    fn sign_and_verify_roundtrip_and_tamper_detection() {
        let signer = Signer256::from_seed(&[7u8; 32]);
        let scopes = vec!["clinical.read".to_string()];
        let h = entry_hash(GENESIS, &input("2026-01-01T00:00:00Z", &scopes));
        let sig = signer.sign_hex(&h);
        assert!(signer.verify_hex(&h, &sig));
        // A tampered hash fails verification.
        let tampered = entry_hash(GENESIS, &input("2026-01-02T00:00:00Z", &scopes));
        assert!(!signer.verify_hex(&tampered, &sig));
    }
}

//! The consent authorization rules, evaluated over ledger entries a storage adapter has already
//! fetched: is there an active grant that covers a request *right now*, and does the hash chain still
//! verify? Pure — the adapter supplies the entries, the current time, and the signer.

use std::collections::HashSet;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::ledger::{GENESIS, HashInput, Signer256, entry_hash};
use crate::model::{DataKind, LedgerEntry, scope_covers};

/// The grant ids that have been revoked (a `revoke` entry references the grant it revokes).
fn revoked_ids(entries: &[LedgerEntry]) -> HashSet<Uuid> {
    entries
        .iter()
        .filter(|e| e.action == "revoke")
        .map(|e| e.grant_id)
        .collect()
}

/// Is there an active grant to `grantee` whose scopes include `scope` **exactly**, unrevoked and
/// unexpired as of `now`? This is the authorization source of truth (rewrite-plan §4c): the caller
/// asks it before exposing a patient's data.
pub fn has_active_grant(
    entries: &[LedgerEntry],
    grantee: &str,
    scope: &str,
    now: OffsetDateTime,
) -> bool {
    let revoked = revoked_ids(entries);
    entries.iter().any(|e| {
        e.action == "grant"
            && e.grantee == grantee
            && !revoked.contains(&e.grant_id)
            && e.scopes.iter().any(|s| s == scope)
            && e.expires_at.map(|exp| exp > now).unwrap_or(true)
    })
}

/// Is there an active grant to `grantee` whose scopes cover (`action`, `kind`) per [`scope_covers`],
/// unrevoked and unexpired as of `now`? The hybrid cross-practice gate (Plane A, A1): a standing
/// `care_relationship` grant (scope `read:core`) covers core kinds but not sensitive ones, which need
/// their own `read:<kind>` grant or break-glass; legacy coarse scopes still cover every kind.
pub fn has_active_grant_kind(
    entries: &[LedgerEntry],
    grantee: &str,
    action: &str,
    kind: DataKind,
    now: OffsetDateTime,
) -> bool {
    let revoked = revoked_ids(entries);
    entries.iter().any(|e| {
        e.action == "grant"
            && e.grantee == grantee
            && !revoked.contains(&e.grant_id)
            && e.scopes.iter().any(|s| scope_covers(s, action, kind))
            && e.expires_at.map(|exp| exp > now).unwrap_or(true)
    })
}

/// Re-walk the chain, checking each entry's hash links to its predecessor, its own hash recomputes,
/// and its signature is valid. Returns the `seq` of the first entry that fails, or `None` when the
/// whole chain verifies. `entries` must be in chain (`seq`) order.
pub fn verify_chain(entries: &[LedgerEntry], signer: &Signer256) -> Option<i64> {
    let mut prev = GENESIS.to_string();
    for e in entries {
        let created_s = e.created_at.format(&Rfc3339).unwrap_or_default();
        let expires_s = e.expires_at.and_then(|x| x.format(&Rfc3339).ok());
        let recomputed = entry_hash(
            &prev,
            &HashInput {
                action: &e.action,
                patient_id: &e.patient_id.to_string(),
                grant_id: &e.grant_id.to_string(),
                grantee: &e.grantee,
                grant_type: &e.grant_type,
                scopes: &e.scopes,
                expires_at: expires_s.as_deref(),
                created_at: &created_s,
            },
        );
        let good = e.prev_hash == prev
            && recomputed == e.entry_hash
            && signer.verify_hex(&e.entry_hash, &e.signature);
        if !good {
            return Some(e.seq);
        }
        prev = e.entry_hash.clone();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GrantType;
    use time::macros::datetime;

    /// One entry to build: `(action, grant_id, grantee, scopes, expires_at)`.
    type Spec<'a> = (
        &'a str,
        Uuid,
        &'a str,
        &'a [&'a str],
        Option<OffsetDateTime>,
    );

    /// Build a properly chained + signed ledger from a list of entries, mirroring what a persistence
    /// adapter does on append (sort scopes, hash over the previous tip, sign).
    fn chain(signer: &Signer256, specs: &[Spec<'_>]) -> Vec<LedgerEntry> {
        let patient = Uuid::from_u128(0xBEEF);
        let mut prev = GENESIS.to_string();
        let mut out = Vec::new();
        for (seq, (action, grant_id, grantee, scopes, expires_at)) in specs.iter().enumerate() {
            let mut scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
            scopes.sort();
            let created_at = datetime!(2026-01-01 00:00:00 UTC);
            let created_s = created_at.format(&Rfc3339).unwrap_or_default();
            let expires_s = expires_at.and_then(|x| x.format(&Rfc3339).ok());
            let hash = entry_hash(
                &prev,
                &HashInput {
                    action,
                    patient_id: &patient.to_string(),
                    grant_id: &grant_id.to_string(),
                    grantee,
                    grant_type: GrantType::CareRelationship.as_str(),
                    scopes: &scopes,
                    expires_at: expires_s.as_deref(),
                    created_at: &created_s,
                },
            );
            let signature = signer.sign_hex(&hash);
            out.push(LedgerEntry {
                seq: seq as i64,
                id: *grant_id,
                action: action.to_string(),
                patient_id: patient,
                grant_id: *grant_id,
                grantee: grantee.to_string(),
                grant_type: GrantType::CareRelationship.as_str().to_string(),
                scopes,
                purpose: None,
                legal_basis: None,
                expires_at: *expires_at,
                created_at,
                prev_hash: prev.clone(),
                entry_hash: hash.clone(),
                signature,
            });
            prev = hash;
        }
        out
    }

    #[test]
    fn active_grant_is_visible_and_revocation_hides_it() {
        let signer = Signer256::from_seed(&[3u8; 32]);
        let g = Uuid::from_u128(1);
        let granted = chain(
            &signer,
            &[("grant", g, "practice:x", &["clinical.read"], None)],
        );
        let now = datetime!(2026-06-01 00:00:00 UTC);
        assert!(has_active_grant(
            &granted,
            "practice:x",
            "clinical.read",
            now
        ));
        // A different grantee or scope does not match.
        assert!(!has_active_grant(
            &granted,
            "practice:y",
            "clinical.read",
            now
        ));
        assert!(!has_active_grant(
            &granted,
            "practice:x",
            "clinical.write",
            now
        ));

        // Revoking that grant hides it.
        let revoked = chain(
            &signer,
            &[
                ("grant", g, "practice:x", &["clinical.read"], None),
                ("revoke", g, "", &[], None),
            ],
        );
        assert!(!has_active_grant(
            &revoked,
            "practice:x",
            "clinical.read",
            now
        ));
    }

    #[test]
    fn expired_grant_is_not_active() {
        let signer = Signer256::from_seed(&[5u8; 32]);
        let g = Uuid::from_u128(2);
        let expiry = datetime!(2026-02-01 00:00:00 UTC);
        let entries = chain(&signer, &[("grant", g, "app:a", &["read:*"], Some(expiry))]);
        // Before expiry: active, and covers a sensitive kind via the wildcard.
        let before = datetime!(2026-01-15 00:00:00 UTC);
        assert!(has_active_grant(&entries, "app:a", "read:*", before));
        assert!(has_active_grant_kind(
            &entries,
            "app:a",
            "read",
            DataKind::MentalHealth,
            before
        ));
        // After expiry: nothing is active.
        let after = datetime!(2026-03-01 00:00:00 UTC);
        assert!(!has_active_grant(&entries, "app:a", "read:*", after));
        assert!(!has_active_grant_kind(
            &entries,
            "app:a",
            "read",
            DataKind::MentalHealth,
            after
        ));
    }

    #[test]
    fn verify_chain_passes_for_a_signed_chain_and_flags_tampering() {
        let signer = Signer256::from_seed(&[9u8; 32]);
        let mut entries = chain(
            &signer,
            &[
                (
                    "grant",
                    Uuid::from_u128(10),
                    "practice:x",
                    &["read:core"],
                    None,
                ),
                ("grant", Uuid::from_u128(11), "app:b", &["read:*"], None),
            ],
        );
        assert_eq!(
            verify_chain(&entries, &signer),
            None,
            "a signed chain verifies"
        );

        // Tamper with the first entry's stored scopes without re-hashing/re-signing.
        entries[0].scopes = vec!["read:*".to_string()];
        assert_eq!(
            verify_chain(&entries, &signer),
            Some(0),
            "a tampered entry is flagged at its seq"
        );

        // A different key cannot verify the signatures.
        let other = Signer256::from_seed(&[1u8; 32]);
        let clean = chain(
            &other,
            &[(
                "grant",
                Uuid::from_u128(12),
                "practice:z",
                &["read:core"],
                None,
            )],
        );
        assert_eq!(
            verify_chain(&clean, &signer),
            Some(0),
            "wrong signer is rejected"
        );
    }
}

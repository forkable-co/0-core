//! Consent ledger types. The ledger is **append-only**: a grant and its later revocation are both
//! entries; nothing is mutated. Each entry is hash-chained to the previous and signed (see
//! [`crate::ledger`]). This is the authorization source of truth (rewrite-plan §4c): the patient
//! owns the record, and every other party — clinician, plugin, AI — holds a typed grant.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// The kind of consent relationship (rewrite-plan §4c grant taxonomy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantType {
    /// Standing access from enrolment with a practice — covers the normal GP day.
    CareRelationship,
    /// Time-boxed access for a specific episode (e.g. a referral to a specialist).
    Episodic,
    /// Emergency "break-glass" access — minimal, time-boxed, audited, justified after the fact.
    BreakGlass,
    /// The patient granted a third party / app / whānau member directly.
    ThirdParty,
    /// Consent for AI processing or secondary (research) use of the patient's data.
    AiSecondaryUse,
    /// A guardian / caregiver / proxy acting for the patient — access derived from a relationship
    /// edge in the person graph (see the `relationships` crate).
    Proxy,
}

impl GrantType {
    pub fn as_str(self) -> &'static str {
        match self {
            GrantType::CareRelationship => "care_relationship",
            GrantType::Episodic => "episodic",
            GrantType::BreakGlass => "break_glass",
            GrantType::ThirdParty => "third_party",
            GrantType::AiSecondaryUse => "ai_secondary_use",
            GrantType::Proxy => "proxy",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "care_relationship" => GrantType::CareRelationship,
            "episodic" => GrantType::Episodic,
            "break_glass" => GrantType::BreakGlass,
            "third_party" => GrantType::ThirdParty,
            "ai_secondary_use" => GrantType::AiSecondaryUse,
            "proxy" => GrantType::Proxy,
            _ => return None,
        })
    }
}

/// A **data-kind**: the category of clinical content a read/write touches (Plane A design, phase A1).
/// It is the axis the hybrid cross-practice posture turns on — a standing `care_relationship` grant
/// conveys the **core** kinds by default, while **sensitive** kinds need an explicit patient grant or
/// break-glass (decision 2026-11-03, §6.2 of the design). The variants map to the record's clinical
/// surfaces; `scope_covers` / `ConsentService::check_access_kind` use `is_core()` to apply the split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataKind {
    // --- core (shared by default to a care-relationship practice) ---
    Demographics,
    Allergy,
    Alert,
    Medication,
    Problem,
    Immunisation,
    Observation,
    Lab,
    /// Free-text consultation notes — core by policy, but an individual note may be flagged
    /// confidential (A1c) to exclude it; the per-note flag, not the kind, carries that.
    Note,
    Encounter,
    // --- sensitive (withheld by default; need an explicit grant or break-glass) ---
    MentalHealth,
    SexualReproductive,
    Addiction,
    FamilyViolence,
    Genetic,
}

impl DataKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DataKind::Demographics => "demographics",
            DataKind::Allergy => "allergy",
            DataKind::Alert => "alert",
            DataKind::Medication => "medication",
            DataKind::Problem => "problem",
            DataKind::Immunisation => "immunisation",
            DataKind::Observation => "observation",
            DataKind::Lab => "lab",
            DataKind::Note => "note",
            DataKind::Encounter => "encounter",
            DataKind::MentalHealth => "mental_health",
            DataKind::SexualReproductive => "sexual_reproductive",
            DataKind::Addiction => "addiction",
            DataKind::FamilyViolence => "family_violence",
            DataKind::Genetic => "genetic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "demographics" => DataKind::Demographics,
            "allergy" => DataKind::Allergy,
            "alert" => DataKind::Alert,
            "medication" => DataKind::Medication,
            "problem" => DataKind::Problem,
            "immunisation" => DataKind::Immunisation,
            "observation" => DataKind::Observation,
            "lab" => DataKind::Lab,
            "note" => DataKind::Note,
            "encounter" => DataKind::Encounter,
            "mental_health" => DataKind::MentalHealth,
            "sexual_reproductive" => DataKind::SexualReproductive,
            "addiction" => DataKind::Addiction,
            "family_violence" => DataKind::FamilyViolence,
            "genetic" => DataKind::Genetic,
            _ => return None,
        })
    }

    /// Whether this kind is in the **safety core** shared by default across practices. The complement
    /// is the sensitive set that a standing care-relationship grant does not reach.
    pub fn is_core(self) -> bool {
        !matches!(
            self,
            DataKind::MentalHealth
                | DataKind::SexualReproductive
                | DataKind::Addiction
                | DataKind::FamilyViolence
                | DataKind::Genetic
        )
    }
}

/// Does a grant `scope` token cover an (`action`, `kind`) request? The scope grammar (A1):
/// - `"<action>:<kind>"` — exactly that kind (e.g. `read:medication`);
/// - `"<action>:core"` — every core kind (the enrolment grant's standing scope);
/// - `"<action>:*"` — every kind, including sensitive (an explicit broad patient grant);
/// - a **legacy coarse** scope (`patient.<action>`, `clinical.<action>`, or bare `<action>`) — treated
///   as covering every kind, so pre-A1 grants keep working unchanged.
///
/// Sensitive kinds are reachable only via `"<action>:<that-kind>"`, `"<action>:*"`, or a legacy coarse
/// grant — never via `"<action>:core"`. `action` is `"read"` or `"write"`.
pub fn scope_covers(scope: &str, action: &str, kind: DataKind) -> bool {
    match scope.split_once(':') {
        Some((a, sel)) if a == action => {
            sel == "*" || sel == kind.as_str() || (sel == "core" && kind.is_core())
        }
        Some(_) => false,
        // No ':' → legacy coarse scope. Covers every kind for its action.
        None => {
            scope == action
                || scope == format!("patient.{action}")
                || scope == format!("clinical.{action}")
        }
    }
}

/// A typed, resolvable consent **grantee** — the party a grant is issued to (Plane A design, phase
/// A0). It serialises to and from the ledger's `grantee` **string token** (`<kind>:<id>`), so the
/// stored representation is unchanged and existing grants round-trip byte-for-byte; this is just the
/// typed face of a scheme that was previously stringly-typed and built with ad-hoc `format!`s. Making
/// it a type is what lets later phases pattern-match (membership rollup, proxy derivation) instead of
/// string-sniffing.
///
/// `Practice`/`Provider`/`Org` are UUID-keyed (org nodes / provider ids). `Proxy` currently carries
/// the proxy's NHI (its token today); re-keying it to the person-graph relationship-edge id is an A2
/// concern, so A0 preserves the existing string. `App` is an opaque patient-authorised id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grantee {
    /// A practice (the Plane-B tenant / org node) — the standing care-relationship grantee.
    Practice(Uuid),
    /// An individual provider (HPI provider id once that integration lands; internal id until then).
    Provider(Uuid),
    /// A proxy / guardian / whānau member acting for the patient. Carries the proxy's NHI today.
    Proxy(String),
    /// An external organisation (a referral target, another practice's org node).
    Org(Uuid),
    /// A patient-authorised app / third party, by opaque id.
    App(String),
}

impl Grantee {
    /// The stored ledger token for this grantee (`<kind>:<id>`).
    pub fn as_token(&self) -> String {
        match self {
            Grantee::Practice(id) => format!("practice:{id}"),
            Grantee::Provider(id) => format!("provider:{id}"),
            Grantee::Proxy(nhi) => format!("proxy:{nhi}"),
            Grantee::Org(id) => format!("org:{id}"),
            Grantee::App(id) => format!("app:{id}"),
        }
    }

    /// Parse a stored token back into a typed grantee. `None` for an unknown kind or a malformed id.
    /// The `app:` id may itself contain `:`; every other kind takes the remainder as a single field.
    pub fn parse(token: &str) -> Option<Self> {
        let (kind, rest) = token.split_once(':')?;
        Some(match kind {
            "practice" => Grantee::Practice(rest.parse().ok()?),
            "provider" => Grantee::Provider(rest.parse().ok()?),
            "proxy" => Grantee::Proxy(rest.to_string()),
            "org" => Grantee::Org(rest.parse().ok()?),
            "app" => Grantee::App(rest.to_string()),
            _ => return None,
        })
    }
}

impl std::fmt::Display for Grantee {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.as_token())
    }
}

/// A patient's **custody posture** — how their record is held (docs/data-sovereignty.md). Two
/// first-class modes, one platform: the relational custodian core, or genuine patient-held sovereignty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Posture {
    /// Custodian mode: the relational core holds the record; the consent ledger + in-query predicates
    /// enforce access. The default for every patient until they opt in.
    Vanilla,
    /// Fully sovereign: the patient holds the record; the practice reads only granted, sealed segments.
    /// A true no-grant emergency may find nothing readable — the honest trade the patient accepts.
    Sovereign,
    /// Sovereign with a custodian copy kept as an audited break-glass fallback for emergencies.
    SovereignWithCustodianFallback,
}

impl Posture {
    pub fn as_str(self) -> &'static str {
        match self {
            Posture::Vanilla => "vanilla",
            Posture::Sovereign => "sovereign",
            Posture::SovereignWithCustodianFallback => "sovereign_with_custodian_fallback",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "vanilla" => Posture::Vanilla,
            "sovereign" => Posture::Sovereign,
            "sovereign_with_custodian_fallback" => Posture::SovereignWithCustodianFallback,
            _ => return None,
        })
    }
    /// Whether the record is read via the sovereign (sealed-segment) path rather than the relational core.
    pub fn is_sovereign(self) -> bool {
        matches!(
            self,
            Posture::Sovereign | Posture::SovereignWithCustodianFallback
        )
    }
}

/// One entry in a sovereign patient's record manifest: a segment plus the metadata to scope reads by.
///
/// The `id` is the segment's content id (hex). `epoch_day` is the rotation-cadence window it belongs to
/// (local-offset day) — the finest native scope, since the patient rotates the group secret per window.
/// `episode` / `kind` are optional labels for "this episode" / "just observations" style reads. All of
/// this is a **read-time filter**, not an access boundary: the reader can still only open what its keys
/// permit; the cryptographic grant is the boundary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Hex of the 32-byte segment content id.
    pub id: String,
    /// The rotation-cadence window (local-offset day) this segment covers.
    pub epoch_day: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The practice's **reader-state** for a sovereign patient: its joined group and the record manifest.
///
/// `group_bytes` is a serialised sovereign group (opaque key material; consent never interprets it,
/// and an adapter encrypts it at rest). `manifest` lists the segments that make up the patient's
/// record, each tagged for scoping.
#[derive(Clone, Debug)]
pub struct ReaderState {
    pub group_bytes: Vec<u8>,
    pub manifest: Vec<ManifestEntry>,
}

/// Ledger action — append-only, so revocation is a new entry referencing the original grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Grant,
    Revoke,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Grant => "grant",
            Action::Revoke => "revoke",
        }
    }
}

/// Input for a new grant.
#[derive(Clone, Debug)]
pub struct NewGrant {
    pub patient_id: Uuid,
    /// Who is granted access — a principal id (provider, plugin/service account, or person).
    pub grantee: String,
    pub grant_type: GrantType,
    /// The scopes the grant confers (e.g. `clinical.read`, `patient.read`).
    pub scopes: Vec<String>,
    pub purpose: Option<String>,
    /// The lawful basis recorded against the grant (e.g. "enrolment", "HIPC rule 11", "patient consent").
    pub legal_basis: Option<String>,
    /// Absolute expiry; `None` = until revoked.
    pub expires_at: Option<OffsetDateTime>,
}

/// A ledger entry as stored — the hash-chained, signed append-only record.
#[derive(Clone, Debug, Serialize)]
pub struct LedgerEntry {
    pub seq: i64,
    pub id: Uuid,
    pub action: String,
    pub patient_id: Uuid,
    /// For a grant, this entry's grant id; for a revoke, the grant being revoked.
    pub grant_id: Uuid,
    pub grantee: String,
    pub grant_type: String,
    pub scopes: Vec<String>,
    pub purpose: Option<String>,
    pub legal_basis: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub prev_hash: String,
    pub entry_hash: String,
    pub signature: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grantee_token_roundtrips_and_matches_legacy_strings() {
        let id = Uuid::from_u128(0x1234);
        // Each variant round-trips through its token.
        for g in [
            Grantee::Practice(id),
            Grantee::Provider(id),
            Grantee::Proxy("ZAA0010".into()),
            Grantee::Org(id),
            Grantee::App("patient-app".into()),
        ] {
            assert_eq!(Grantee::parse(&g.as_token()), Some(g.clone()), "{g}");
        }
        // The token is byte-identical to the pre-A0 ad-hoc strings (no behaviour change, no migration).
        assert_eq!(Grantee::Practice(id).as_token(), format!("practice:{id}"));
        assert_eq!(Grantee::Proxy("ZAA0010".into()).as_token(), "proxy:ZAA0010");
        // An app id may contain ':'.
        assert_eq!(
            Grantee::parse("app:vendor:xyz"),
            Some(Grantee::App("vendor:xyz".into()))
        );
        // Unknown kind / malformed id → None.
        assert_eq!(Grantee::parse("wat:1"), None);
        assert_eq!(Grantee::parse("practice:not-a-uuid"), None);
        assert_eq!(Grantee::parse("no-colon"), None);
    }

    #[test]
    fn scope_grammar_applies_the_core_sensitive_split() {
        // read:core covers core kinds, never sensitive ones.
        assert!(scope_covers("read:core", "read", DataKind::Medication));
        assert!(scope_covers("read:core", "read", DataKind::Note));
        assert!(!scope_covers("read:core", "read", DataKind::MentalHealth));
        assert!(!scope_covers(
            "read:core",
            "read",
            DataKind::SexualReproductive
        ));
        // A sensitive kind needs its explicit scope (or the wildcard).
        assert!(scope_covers(
            "read:mental_health",
            "read",
            DataKind::MentalHealth
        ));
        assert!(scope_covers("read:*", "read", DataKind::MentalHealth));
        // Action must match.
        assert!(!scope_covers("read:core", "write", DataKind::Medication));
        assert!(scope_covers(
            "write:medication",
            "write",
            DataKind::Medication
        ));
        // Legacy coarse scopes cover every kind for their action (pre-A1 grants unaffected).
        assert!(scope_covers("patient.read", "read", DataKind::MentalHealth));
        assert!(scope_covers("clinical.read", "read", DataKind::Allergy));
        assert!(!scope_covers("patient.read", "write", DataKind::Allergy));
        // Round-trip + classification.
        assert_eq!(
            DataKind::parse("mental_health"),
            Some(DataKind::MentalHealth)
        );
        assert!(DataKind::Allergy.is_core() && !DataKind::Genetic.is_core());
    }
}

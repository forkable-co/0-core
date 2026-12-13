# consent-core

The pure consent-ledger domain for the [0 suite](https://github.com/forkable-co/0-core) — the
authorization source of truth's types, tamper-evidence crypto and access rules, with no persistence,
tenancy or platform dependency.

- `model` — the grant taxonomy (`GrantType`, `Grantee`), the clinical `DataKind` core/sensitive split
  and the `scope_covers` scope grammar, the custody `Posture`, the sovereign `ReaderState` /
  `ManifestEntry`, and the stored `LedgerEntry` / `NewGrant` / `Action` shapes.
- `ledger` — the append-only tamper-evidence core: the canonical hash-chain encoding (`entry_hash`
  over `HashInput`) and `Signer256`, an Ed25519 signer/verifier. Given a 32-byte seed it is pure;
  verification needs only the public key. Sourcing that seed (env / KMS) belongs to the adapter.
- `authz` — the authorization rules: `has_active_grant` / `has_active_grant_kind` (is there an
  active, unrevoked, unexpired grant covering this request as of `now`?) and `verify_chain` (re-walk
  the chain, returning the first broken `seq` or `None`).

All of this computes over values a storage adapter has already fetched, so the crate is infallible
(no error type) and free of any clock, database or key store. A consuming app's **adapter** owns the
Postgres persistence (the advisory-locked append), the `CONSENT_SIGNING_SEED` / reader-state key
sourcing, and the event/kernel wiring.

Licensed under MPL-2.0.

# 0-core

Shared **backend substrate** (Rust crates) for the 0 suite — the backend sibling of
[`0-ui`](https://github.com/forkable-co/0-ui). Apps in the suite (care0, plan0, …) import these
crates by version instead of re-implementing the same capabilities and rules.

The suite spans health and social services, where different people use different apps but must honour
the **same** rules. 0-core is where those rules and shared capabilities live once, authoritatively,
in the open.

## What belongs here — the core/adapter split

Everything in this repo is the **pure, platform-free layer**:

- **Horizontal capabilities** — sector-agnostic plumbing (e.g. `matrix-appservice`: a Matrix
  application-service substrate). App-specific behaviour is injected through trait **ports**.
- **Vertical domain cores** (`*-core`, added over time) — business rules, calculations and
  inclusions/exclusions as a domain model. Reused by importing the crate, not by configuring a
  generic engine.

What does **not** belong here: persistence (SQL, migrations), tenancy/RLS, an app's platform kernel,
HTTP composition, or branding. Those live in **adapter crates inside each app repo**, which depend on
the cores here and implement their ports.

```
app repo (care0, plan0)   composition root + app glue (routes, branding, event payloads)
        │  depends on
adapter crates (app repo)  persistence · tenancy · kernel wiring · port impls
        │  depends on
0-core (this repo)         pure rules + capabilities — published, open source   ← you are here
```

This boundary is enforced in CI by `scripts/check-core-boundary.sh`: no crate here may depend on a
persistence, tenancy or kernel crate.

## Governance

- Each crate is semver-versioned and licensed **MPL-2.0**; a breaking rule change is a major version.
- The crates' own test suites are the conformance spec — the evidence that the rules are enforced.
- Reference data ships as versioned artifacts inside the crate that owns it.

## Crates

| Crate | Kind | What it is |
| --- | --- | --- |
| [`matrix-appservice`](crates/matrix-appservice) | horizontal | Reusable Matrix application-service substrate: provisioning, org-custodied cross-signing + key backup, the AS HTTP surface, and role-alias resolution via a port. |

## Develop

```
cargo fmt --all --check
cargo clippy --workspace --all-targets   # -D warnings in CI
cargo test --workspace
cargo deny check
./scripts/check-core-boundary.sh
```

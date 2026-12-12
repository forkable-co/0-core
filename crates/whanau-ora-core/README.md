# whanau-ora-core

The pure [Whānau Ora](https://en.wikipedia.org/wiki/Wh%C4%81nau_Ora) planning domain for the
[0 suite](https://github.com/forkable-co/0-core) — the authoritative implementation of the planning,
reviewed-assessment, funding and reporting rules, with no persistence, tenancy or platform dependency.

- `model` — the `Case` aggregate, its `Command` set and `Actor` authorization, and `Case::apply` (the
  funding state machine, assessment invariants, budget arithmetic, no-self-approval, role gates).
- `suggestions` — a strict allowlist parser for LLM-proposed goals/actions.
- `reporting` — the versioned reporting catalog (`data/catalog.json`), field validation, and the
  report-row builders.
- `workbook` — a dependency-free XLSX export of report rows.

Authorization is by an injected `Actor`; failures are this crate's own `Error`. Storage lives in a
consuming app's **adapter** crate, which maps `Error` onto its own taxonomy. The tests in
`tests/domain.rs` are the conformance spec — the evidence the rules are enforced.

Licensed under MPL-2.0.

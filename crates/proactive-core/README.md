# proactive-core

The pure proactive-care (recall / care-gap) domain for the
[0 suite](https://github.com/forkable-co/0-core): a deterministic rules engine that derives which
patients are **due** for a recall or screening from caller-supplied `PatientFacts` and a practice's
`Rule`s.

Pure — no persistence, no kernel, no clock; the caller passes the facts and the as-of date.

- **`engine`** — evaluates `Rule`s against `PatientFacts` to produce `DueRecall` `Trigger`s.
- **`model`** — the `Recall` value type.

Persistence, kernel wiring and scheduling belong in a consuming app's adapter.

MPL-2.0.

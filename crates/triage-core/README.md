# triage-core

The pure allocation-list / triage prioritisation domain for the
[0 suite](https://github.com/forkable-co/0-core): a practice-defined, deterministic rules engine over
a care request's facts, under a **system-owned clinical-urgency floor** that no practice rule can
lower — the need-ranked replacement for first-come / price-first booking.

Everything is pure (no persistence, no kernel, no clock):

- **`engine`** — `evaluate` ranks `RequestFacts` against a practice's `Rule`s; rules only raise priority.
- **`floor`** — the system-owned clinical-urgency floor (red-flag → minimum `UrgencyBand`).
- **`model`** — allocation item / status / disposition value types.
- **`ethnicity`** — the equity grouping, deliberately kept out of `engine::RequestFacts` so no rule can key off it.
- **`simulate`** — run a cohort through the engine under baseline vs candidate rules and aggregate.
- **`starter`** — an illustrative starter rule-pack a practice can adopt or fork.

Persistence, kernel wiring and the deprivation-source port belong in a consuming app's adapter.

MPL-2.0.

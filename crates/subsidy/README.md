# subsidy

The shared Subsidy/GMS/Capitation funding engine for the
[0 suite](https://github.com/forkable-co/0-core) — the funding-derivation logic that primary-care
systems otherwise copy across their patient-register, clinical, accounts and PHO-export modules,
here **once**.

Pure: no I/O, no DB, no clock. Phase 0 resolves a patient's **funding category** from their
attributes at the date of service. It deliberately does **not** hard-code dollar rates or statutory
age thresholds — those are reference data, **injected** via `SubsidyRules` and versioned by the
caller, never baked in.

> ⚠️ The category precedence is provisional and the tests are *characterization* tests (they lock
> current behaviour, not statutory correctness). Validate against a reference dataset before relying
> on it.

MPL-2.0.

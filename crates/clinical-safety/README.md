# clinical-safety

A pure prescribing-safety decision engine for the [0 suite](https://github.com/forkable-co/0-core).

The caller supplies the candidate warnings (from a drug-data provider — e.g. NZF/MIMS) and the
patient context; this engine decides **block vs warn**, applies suppression, and orders the warnings
for display. No I/O, no clock, no persistence. The one true hard block is a Severity-3
drug-drug/substance interaction.

Patient-safety-critical, so the rules are ported exactly and exhaustively tested (including property
tests).

> ⚠️ The rules are ported from decompiled legacy logic. Before any production use, differential-test
> them against the legacy reference output — see the crate-level docs.

MPL-2.0.

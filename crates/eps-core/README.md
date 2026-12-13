# eps-core

The pure NZePS e-prescribing core for the [0 suite](https://github.com/forkable-co/0-core) — no
network, no database, no platform kernel:

- **`scid`** — SCID token generation (byte-exact port; the pharmacy scan depends on it),
- **`cda`** — the CDA R2 prescription document and `<NZePSMessage>`/`<HIEMessage>` envelope,
- **`codec`** — the per-item payload seam (`SandboxCodec` passes through; a conformant AES/compression
  codec drops in behind `EpsPayloadCodec`),
- **`model`** — the `EpsScript`/`EpsScriptItem` value types,
- **`lifecycle`** — the typed script/item status state machine; illegal transitions are refused.

Persistence, kernel wiring and the auto-mint reactor belong in a consuming app's adapter. The crate
has its own `EpsError`/`EpsResult`; it never depends on an app error type.

MPL-2.0.

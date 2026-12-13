# billing-core

The pure money / GST domain for primary-care billing, part of the
[0 suite](https://github.com/forkable-co/0-core).

- **`money`** — exact-decimal (`rust_decimal`) arithmetic and the **date-driven** `GstSplit` (GST is a
  function of the service date, derived, never stored).
- **`model`** — the `Transaction` / `InvoiceLine` / `NewLine` value types (co-pay = fee − subsidy
  floored at 0; one polymorphic transaction kind).

Pure: no persistence, no kernel, no clock. Persistence (the `trans` table), kernel wiring and balance
queries belong in a consuming app's adapter.

MPL-2.0.

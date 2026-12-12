# identifiers

Validation for health-sector identifiers, for the [0 suite](https://github.com/forkable-co/0-core).
Pure and dependency-light (serde only).

- **NHI** — New Zealand National Health Index check digit (HISO 10046 mod-23), old and new formats.
- **IHI** — Australian Individual Healthcare Identifier.
- **CSC / HUHC card** — card-number check digit.

```rust
use identifiers::nhi::is_valid_nhi;
assert!(!is_valid_nhi("not-an-nhi"));
```

Check-digit algorithms are locked by self-consistency tests; validate against official test vectors
before production use. Licensed under MPL-2.0.

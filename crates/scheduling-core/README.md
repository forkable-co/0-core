# scheduling-core

The pure appointment-scheduling domain for the [0 suite](https://github.com/forkable-co/0-core) — no
persistence, no kernel:

- **`slots`** — free-slot computation over availability windows and busy intervals, with a
  `BookingError` validation result.
- **`tz`** — practice wall-clock ↔ UTC conversion and day-bounds (roster minutes are local time).
- **`roster`** — expand roster rules + exceptions into concrete availability windows for a date, then
  reuse `slots` to compute free slots.
- **`resource`** — resource / roster domain value types (clinics, reservations, rules).
- **`model`** — the `Availability` view type.

Persistence (the roster store), kernel wiring and the booking board belong in a consuming app's
adapter.

MPL-2.0.

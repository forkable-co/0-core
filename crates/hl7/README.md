# hl7

A pure, dependency-free **HL7v2.x** reader for the [0 suite](https://github.com/forkable-co/0-core),
and a typed projection of the message that matters first for inbound clinical data: the lab result,
**`ORU^R01`**.

Two layers:

- **`tokenizer`** — the generic v2 structure. A `Message` is segments split on the segment
  terminator, each a `Segment` of fields → components → repeats → subcomponents, using the encoding
  characters declared in `MSH-1`/`MSH-2` (the `MSH` field-offset quirk is handled so `MSH-n` reads
  uniformly). Escape sequences are decoded on read.
- **`oru`** — `parse_oru` turns a raw message into an `OruMessage`: the patient identifier, the
  sending facility, and one `LabReport` per `OBR` (panel) carrying its `OBX` analytes with value,
  units, reference range, abnormal flag and result status.

Nothing here touches a database, an event bus or a clinical record, and parsing is **total** —
malformed input is an `Hl7Error`, never a panic. Mapping a `LabReport` into an app's orders loop and
longitudinal record is the consuming app's job.

MPL-2.0.

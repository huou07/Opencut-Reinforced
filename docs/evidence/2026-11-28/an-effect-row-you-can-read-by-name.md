# An effect row you can read by name

Date: 2026-11-28

Host: `debian` (i5-13500T, Debian 13, Rust 1.9x, `cargo test --offline`).

Increment: capability-matrix row **Typed effect graph with scope + versioning**,
whose recorded residual was "a value is still a struct FIELD rather than a keyed
map on disk … two entries of the same kind cannot hold different parameter NAMES".

## What the file used to say

```json
{"kind": "brightness", "value": {"amount_milli": 30}}
```

and what it says now

```json
{"kind": "brightness", "parameters": {"amount_milli": 30}}
```

with a control at its neutral omitted entirely:

```json
{"kind": "contrast", "parameters": {}}
```

The difference is not cosmetic. The old shape was produced by `serde`'s derive from
a struct per kind, so the only thing that could read a control was the field name
that struct happened to have. The new shape is produced by reading the schema
table, so a name is looked up in the same list the catalogue, the CLI and the
inspector already use.

## The four things proven, and the mutant that survived

| Claim | Lane | Proof |
|---|---|---|
| Two rows of one kind carry different key sets | `crates/or_core/src/timeline.rs::two_rows_of_one_kind_can_carry_different_controls` | a clarity with `radius_milli` beside one without; the neutral key is absent from the second file |
| A row at its neutral omits the control, and only then | `every_effect_schema_covers_every_value_it_carries` | every control either written with its value or omitted while neutral; map length equals the count of non-neutral controls |
| The pre-map spelling still reads | `the_older_value_object_is_still_read` | a glitch `value` object reads as `Glitch { distance_milli: 12_000, band_milli: 30 }` — no transposition; both spellings at once is refused |
| A newer writer's control is named, not called damage | `crates/or_core/src/project_document.rs::a_control_a_newer_writer_added_reads_as_a_newer_writer` | `"spread_milli": 5` in a real encoded project reports `UnknownNamedValue` naming the key |

**Proven red, three ways:**

1. `stored_parameters`' neutral filter removed — two lanes red, including
   `motion_blur writes a control it is neutral on, or omits one it is not`.
2. The map seeded from `spec.min` instead of `spec.neutral` — `brightness at its
   neutral controls still changes the picture`, and `MotionBlur { distance_milli:
   8000, angle_milli_degrees: -360000 }` came back from its own wire shape.
3. The project reader matching only `"unknown parameter"` while the refusal reads
   `"unknown effect parameter"` — a newer control was reported as damage. This was
   a real defect the new lane found, not a planted one; the fix is one word.

**The mutant that SURVIVED**, recorded because it changes what the neutral field is
for: seeding the map from the effect's own `parameter_values()` instead of the
schema stayed green, because `zero_of`'s placeholder table happens to agree with the
schema today. That means the neutral semantics are carried by `from_parameters`
reading `spec.neutral`, not by the constructors — which is the property the second
mutant proves, since seeding from `spec.min` breaks immediately.

## The format boundary

`CURRENT_PROJECT_SCHEMA_VERSION` moved 13 → 14. The payload type is unchanged
(`ProjectStateV8`); only an effect row's spelling moved. The number moved so a
version 13 build reports *"schema version 14 is not supported"* instead of calling
the file damaged, because its own derive would reject the `parameters` key through
`deny_unknown_fields`.

A version 13 file still opens and is rewritten as 14 —
`crates/or_core/src/project_document.rs::{a_version_nine_envelope_is_read_and_rewritten_as_the_current_version, encoding_uses_the_v8_envelope_and_a_trailing_newline}`
cover the envelope, and `crates/or_core/src/application/tests/plan.rs:182` still
carries `{"kind": "brightness", "value": {"amount_milli": 400}}` and passes through
the legacy branch with no migration.

## Cost

Nothing measured, because nothing on a render path changed: a row is read when a
project is opened and written when it is saved. The one allocation per row on read
is a `BTreeMap` beside a decode that already allocates the whole document.

## What is NOT claimed

The matrix row stays **EXISTING_GOOD** for the schema half only insofar as the
residual quoted above is closed; nothing here versions an effect's *behaviour*, and
a saved preset still carries a bare list of rows with no version of its own beyond
`PRESET_VERSION`. If a control's meaning ever changes (not its name or bounds), that
is a different decision and this ADR does not cover it.

# 0022 — An effect row is a keyed map, and the project format is version 14

Status: Implemented (2026-11-28)

Date: 2026-11-28

## Context

An effect was a Rust enum with a struct in each arm, written to disk by the derive
macros as `{"kind": "brightness", "value": {"amount_milli": 30}}`. The capability
matrix recorded what that costs, as the residual on the typed-effect-graph row:

> a value is still a struct FIELD rather than a keyed map on disk: adding a
> parameter to a kind is a schema change the frozen `DurableClipSettings` mirror
> must follow, and two entries of the same kind cannot hold different parameter
> NAMES

Both halves of that sentence are about the same thing. The schema already knows a
control's name, its bounds and its unit — `EffectReference::parameters()` publishes
them, the catalogue lists them, the CLI prints them and the inspector builds its
sliders from them. What the schema did not have was any way to *read a control by
name*, because the only reader was `serde`'s derive, which maps keys to struct
fields and refuses everything it did not expect.

The consequences were not hypothetical. Adding one control to one kind meant
touching the enum, its `parameters()` arm, `parameter_values`, `with_parameter`,
`with_parameter_values`, `from_wire_values`, `changes_the_picture`, the frozen
`DurableVisualSettings` mirror and its drift lane — and the mirror exists precisely
because the file format must not move when the live type does. And two rows of one
kind genuinely could not disagree about which controls they carried, so a UI that
wanted to show "this clarity has a radius and that one does not" had no file in
which to say it.

There was also a question nobody had asked: what does an OLD build do with a file a
NEWER build wrote? Before this decision the answer was "calls it damaged", because
`deny_unknown_fields` on the value struct rejects the new key, and the project
reader's only named-value path understood `unknown variant`, not `unknown field`.

## Decision

- **A control is addressed by name, always.** `EffectReference::from_parameters`
  builds an effect from a wire name plus `(name, value)` pairs, and
  `stored_parameters` reads them back. `parameters()` remains the single table, and
  each `EffectParameterSpec` now carries its own `neutral: i64`.
- **The neutral is declared in the schema, not derived.** Contrast and saturation
  are gains whose identity is 1 000; posterize's identity is 64; pixelate's is
  1 000. A second hand-written default table would be a thing to drift, and the
  identity of a control belongs beside its bounds for exactly the reason
  `is_valid` lives there.
- **A row is `{"kind": …, "parameters": {…}}`.** `parameters` is always written,
  even when empty, so a row at its neutral values still says which kind it is. A
  control equal to its neutral is omitted: a file that repeats a default says
  nothing twice, and the map's length then means "how many controls this row
  actually sets".
- **The pre-map spelling is still read.** `{"kind": …, "value": {…}}` is what every
  file written before version 14 carries, and its keys are already the schema's
  names — the parameter table was derived from those fields — so one reader covers
  both and no document needs migrating to be opened. A row carrying both spellings
  is refused rather than letting one silently win.
- **An unknown control is a newer writer, not damage.** The reader turns
  `unknown effect parameter` into the same named-value refusal as an unknown
  variant. A control the kind does not accept cannot be told apart from one a newer
  build added, so both are named rather than guessed at — and both are refused
  rather than ignored, because a map that silently dropped keys would accept a file
  it does not understand and lose settings.
- **The project format is version 14.** The payload is unchanged; only an effect
  row's spelling moved. The number moved so a version 13 build says "schema version
  14 is not supported" — the sentence that tells a person to open it in a newer OR
  — instead of "version 13 data is invalid".

## Rejected alternatives

- **Keep the struct and add a second `parameters` field.** Two sources of truth for
  one value, and the file would carry both until the struct was dropped.
- **Write both spellings for a transition period.** A file that says the same thing
  twice has no single answer when they disagree, and the reader would have to pick
  a winner anyway — which is the `both spellings` refusal, one version earlier.
- **Store controls as a flat array in schema order.** Compact, and unreadable: a
  person looking at a project file could not tell which number was the radius, and
  a reordered schema would silently reinterpret every file on disk.
- **Derive a default from the type's zero.** Wrong for every gain (a contrast of 0
  is a flat grey frame, not the identity) — the same mistake `changes_the_picture`
  was written to avoid.
- **Migrate version 13 documents on open.** Unnecessary work on every file, and it
  would rewrite a document the user did not ask to touch; the compatibility comes
  from the reader being able to name the old keys, which costs one `Option` arm.
- **Bump the payload type as well.** `ProjectStateV8` is unchanged, and a new
  payload version would force every version of the mirror to be re-verified for a
  change that is entirely local to one row.

## Consequences

- Adding a control to a kind is now: one `EffectParameterSpec` literal with its
  neutral, one arm in `with_parameter_values`, and nothing in the file format — the
  frozen mirror is untouched because it stores the map, not the fields.
- Two rows of one kind can carry different key sets, and the file says which.
- A file written by a newer build is named, not damaged, and a row written by the
  previous build still opens.
- The cost is one allocation per row on the read path and a `BTreeMap` ordering the
  writer does not control; both are invisible next to the fact that a project file
  is read once and written on save.
- `crates/or_core/src/project_document.rs` keeps the drift lane comparing the
  durable mirror against the live type, so the mirror still cannot quietly diverge
  — it now proves the *envelope* matches, which is the part that still has fields.

## Evidence

`docs/evidence/2026-11-28/an-effect-row-you-can-read-by-name.md`.

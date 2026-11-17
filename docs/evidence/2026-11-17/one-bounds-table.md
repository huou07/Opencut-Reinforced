# One bounds table, and the four that could disagree

Date: 2026-11-17
Revision: `3077facf` (the tree this was measured on)

## What was wrong

An effect's limits were written down three times and read four ways:

1. `EffectReference::is_valid` in `crates/or_core/src/timeline.rs` — the rule the
   project enforces at the command edge.
2. A **second, hand-copied table** in `crates/or_render/src/lib.rs`, which
   re-checked every bound before drawing. It existed with a comment saying it was
   the renderer's own guard "because the frame is built from a snapshot a data
   race could have replaced" — but a snapshot cannot carry a value the project
   would refuse, and the copy could only ever disagree.
3. `EffectReference::from_wire_values`, which converted a CLI name and numbers
   into a typed effect and had to know which slot belonged to which field.
4. The catalogue in `crates/or_core/src/effect_catalog.rs`, which supplies the
   default each entry applies.

Nothing checked that these agreed. Widening a control in one of them and
forgetting another produced a clip the app would accept in one path and reject in
another — a picture-level wrong answer, not a compile error. And an agent had no
way to ask *what range does `glow`'s radius accept?* without reading the source.

## What changed

`EffectParameterSpec { name, label, min, max, unit }` is now the declaration, one
entry per value an effect carries, returned by
`EffectReference::parameters()`. `parameter_values()` returns the values in the
same order. `is_valid` is exactly `specs.zip(values).all(|(spec, value)|
spec.holds(value))` — no hand-written bound survives.

Two consequences worth stating:

- **The renderer's copy is deleted.** `crates/or_render/src/lib.rs` now calls
  `effect.is_valid()`. One rule, one function.
- **The schema is discoverable.** `or effects list --json` carries a
  `parameters` array per entry:

```console
$ or effects list --query glow --json
{"count":1,"entries":[{"id":"glow", ... "parameters":[
  {"name":"radius_milli","label":"Radius","min":0,"max":128000,"unit":"milli"},
  {"name":"amount_basis_points","label":"Amount","min":0,"max":10000,"unit":"basis_points"}
]}]}
```

## The lane that keeps it honest

`crates/or_core/src/timeline.rs::every_effect_schema_covers_every_value_it_carries`
walks all seventeen effect variants and, for each one, serialises it and asserts
that every spec's `name` is a key in the effect's **actual wire shape** holding
the value `parameter_values` reports. That is what makes a renamed field loud.

**Proven red.** Renaming `degrees_milli` to `degrees` in the schema produced:

```
assertion `left == right` failed: hue_rotate's schema names degrees but its wire
shape holds Object {"degrees_milli": Number(90000)}
```

A vacuous first draft of this lane also failed on itself — it asserted the wire
names were unique across a list that deliberately contains the catalogue's
defaults *and* an explicit signalling value per variant, so `brightness appeared
twice`. The assertion was wrong, not the code: the overlap is intentional, and
checking a shape twice is harmless. The dedup assertion was removed; the
cross-check stayed.

`an_effect_accepts_its_schema_ends_and_refuses_past_them` pins both ends of three
ranges (`brightness` ±1 000, `grain` size 1–16, `posterize` levels 2–64), because
an off-by-one bound is invisible from the middle of the range.

## What this does not do

It does not give effect *stacks* a versioned on-disk mirror. `TimelineClipV6`
still types `settings` as the live `ClipSettings`, so the settings **shape** is not
pinned per schema version — the larger half of matrix priority #1 and the item
`docs/evidence/2026-11-17/round-twenty-four-status.md` recorded. What this round
removes is the duplicate-bounds class of defect and gives every consumer one
discoverable schema; the versioned mirror remains open and is not claimed.

## Gates

macOS, this host, at the tree this page describes:

| Gate | Result |
|---|---|
| `cargo test --workspace` | all binaries ok, **0 failed** |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 errors |
| `cargo fmt --all -- --check` | clean |
| `or_core` unit lanes | 524 passed |
| `or_render` unit lanes | 83 passed, 1 ignored |
| `check_doc_links.py` | PASS (319 files) |
| `check_doc_routing.py` | PASS (12 pages, 267 documents) |

Debian and Windows are **UNVERIFIED for this revision** and are not claimed.

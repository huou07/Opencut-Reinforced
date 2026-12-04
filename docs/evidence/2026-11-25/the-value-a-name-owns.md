# The value a name owns

Last reviewed: 2026-11-25
Revision audited: `9062f9fb`

The capability matrix row `Typed effect graph with scope + versioning` named two
gaps in its last cell:

> effect parameters are still per-variant struct fields, so one effect kind cannot
> vary its parameter names, and a render still does not pin its own settings
> snapshot

The second clause was already false when it was read: a render pins its settings
through `crates/or_core/src/render_snapshot.rs` (`RenderSnapshot::of`,
`snapshot_sidecar_path`, `clip_settings_digest`), written beside the output at
`crates/or_app_bridge/src/preview.rs:532` and
`crates/or_cli/src/commands.rs:11044`/`:11117`. The first clause was real, and it
was the kind that fails quietly.

## The gap, stated as the mistake it produces

One table already declared every effect's controls — `EffectReference::parameters`
returns an `&'static [EffectParameterSpec]` of `{ name, label, min, max, unit }` —
and the inspector draws its fields from it, the CLI validates against it and the
renderer honours it. What did not exist was a way to *read a value by the name that
table gives it*.

Values travelled as a positional wire shape of three slots: an amount, a radius and
a level count. For most kinds the schema's order and the slots agree. For `Glitch`
they are opposite:

| Schema order | Wire slot |
|---|---|
| `distance_milli` (a displacement, 10..=12 000) | `radius_milli` |
| `band_milli` (a fraction of the picture height, 10..=1 000) | `amount_milli` |

The catalogue's own glitch entry carries `distance_milli: 6_000` and
`band_milli: 60`: a 6-pixel displacement and a band six per cent of the picture
height. A caller holding the schema and reading the slots gave the band a
displacement's slot and the displacement the band's. Nothing failed. Both numbers
are legal for the position they landed in — 60 is a legal displacement and 6 000 is
outside the band's own bound of 1 000, which is how the CLI lane caught it — and
the clip simply looked different: a wrong picture from a right-looking call.

## What was built

Three accessors on `impl EffectReference` in `crates/or_core/src/timeline.rs`:

```rust
pub fn parameter_named(&self, name: &str) -> Option<i64>
pub fn with_parameter(self, name: &str, value: i64) -> Option<Self>
pub fn parameters_named(&self) -> Vec<(&'static str, i64)>
```

`with_parameter` refuses a name the effect does not publish and a value outside the
bound that name declares. Internally it rebuilds through a private per-kind table in
**schema order** (`with_parameter_values`), and that table deliberately does not
delegate to `from_wire_values`: the wire function puts the glitch's band in the
amount slot, so delegating would have converted the schema order into the wire shape
and swapped the two values back — silently, for the same reason the defect existed.

The property that makes the table trustworthy is that the round trip closes: reading
every value by name and rebuilding from it must reproduce the effect it was read
from, exactly, for every kind.

## What the surfaces publish

`EffectCatalogEntryView` gained `parameters: Vec<EffectParameterValueView>` —
`{ name, label, min, max, unit, value }` — in the schema's order, with the value the
entry would actually write rather than a schema default that might be a no-op. The
CLI's `effects list --json` carries the same list. In the window,
`effectFieldText` reads an entry's values by name where it has them and falls back to
the slots only where it does not, and a catalogue pick passes the names through.

## Verification

- Engine: **107** `timeline` lanes, three new —
  `every_effect_reads_back_the_values_it_publishes` walks the whole catalogue plus a
  hand-written variant of all twenty-three kinds;
  `a_parameter_outside_its_published_range_is_refused`;
  `a_glitch_keeps_its_distance_and_its_band_apart`.
- Bridge: **17** `effect_library` lanes, two new —
  `every_entry_publishes_its_values_under_their_own_names`,
  `a_two_value_entry_publishes_both_of_its_numbers_apart`.
- CLI: `crates/or_cli/tests/semantic_cli.rs::the_catalogue_publishes_its_values_under_their_own_names`,
  the **73rd** semantic lane.
- Window: `apps/or_app/test/inspector_effect_units_test.dart` — five lanes, two new.

## Sabotages, and what each proved

| Sabotage | Result |
|---|---|
| the glitch's two values transposed on rebuild | `left: Glitch { distance_milli: 400, band_milli: 12000 }` |
| the grain's two values transposed on rebuild | `grain cannot rebuild amount_basis_points` |
| the bound check dropped | `left: Some(Glow { … amount_basis_points: 10001 }) / right: None` |
| every name reading the first slot | `left: Some(1200) / right: Some(2000)` (sharpen's radius) |
| the listing's value taken from the first slot | `sharpen publishes the value it would actually write: left: Some(1200) right: Some(2000)` |
| the listing's name taken from the label | `left: "amount" / right: "amount_milli"` |
| the CLI publishing the first slot under every name | `glitch."band_milli" applies 6000 outside [10, 1000]` |
| the window's name lookup replaced by the fallback | `Expected: '12' / Actual: '0.25'` |

**One sabotage taught more than the code.** The window's lane at first passed the
slots in wire order and the named map beside them, and the sabotage — `slot()`
returning the fallback — stayed GREEN. The lens was the fixture, not the code: the
fallback and the name agreed on that input, so the lane could not tell them apart.
Passing the slots in SCHEMA order (12 000 in the amount slot) made the two disagree,
and the same sabotage then failed with `Expected: '12' / Actual: '0.25'`. A lane
green under a sabotage is a statement about the sabotage first.

## What is not claimed

A value is still a struct FIELD rather than a keyed map on disk. Adding a parameter
to a kind is a schema change the frozen `DurableClipSettings` mirror must follow, and
two entries of the same kind cannot hold different parameter names — which is the
half of the row's own sentence that remains open. The table says what a value is,
not what it means.

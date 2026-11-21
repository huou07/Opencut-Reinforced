# A library entry that wrote ten times the number its label named

The effect library is the surface a person meets first: pick "Gaussian blur", the
catalogue supplies the amount, Apply draws it. That sentence has a hidden
requirement — the number the catalogue carries has to arrive in the field in the
unit the field's label is written in — and two arms of the mapper broke it in
opposite directions.

## What happened

`EffectCatalogEntryView` carries the model's stored integers: `amountMilli`,
`radiusMilli`, `levels` (`crates/or_app_bridge/src/api/effect_library.rs`,
`entry_view`). The inspector turns each into text for the field that owns it, and
each field turns its text back into the model's unit when Apply runs. Two tables
have to agree:

| field label | read back by | factor |
|---|---|---|
| `Blur (px)`, `Radius (px)`, `Glow radius (px)`, `Clarity radius (px)`, `Pixelate block (px)`, `Motion blur (px)` | `_pixelsToMilliPixels`, `_boundedPixelsToMilli` | ×1 000 |
| `Brightness (%)` and the other milli percentages | `_percentToMilli` | ×10 |
| `Exposure (stops)`, `Hue rotate (°)`, `Spin blur (°)`, `Blur angle (°)` | `_decimalToMilli`, `_degreesToMilliDegrees` | ×1 000 |
| `Glow amount (%)`, `Grain (%)`, `Clarity (%)`, `Lift shadows (%)`, `Recover highlights (%)`, `Zoom blur (%)` | `_basisPercentToBasisPoints` | ×100 |

The mapper that filled those fields divided the blur radius and the sharpen
radius by **100** while every other pixel arm divided by 1 000. The catalogue's
gaussian default is `radius_milli: 4_000` — 4 px — so picking it wrote `40` into
`Blur (px)`, and Apply read that back as 40 000 milli, a 40 px blur. One tap on
a library entry drew a picture nobody asked for.

Found while reading the same function for the reverse question, the five
basis-point amounts were wrong the other way: `glow_amount`, `grain_amount`,
`clarity_amount`, `shadow_lift`, `highlight_recover` and `zoom_blur_amount`
divided the basis-point value by 10 (`_percentText`) as though it were a
milli-percentage, so the catalogue's 5 000 (50 %) arrived as `500`. Apply then
multiplied by 100, got 50 000 basis points, and `_basisPercentToBasisPoints`
refused it as out of range — the effect simply did not apply, and the panel said
"Enter values within the supported ranges".

## Why it survived a green suite

The mapper was a private method of `_EditorInspectorPanelState` and it wrote
straight into `TextEditingController`s, so nothing could call it without a
widget tree. The widget lanes that exercise the library never asserted the text a
pick produced: they asserted that a pick called `onApply` with an id. The
`inspector_field_registry` lane checked that every field the panel *reads* was
registered, which is a different question.

This is the fourth time in this tree that a check was measuring the shape of the
code rather than the number a person ends up seeing; the lesson is the same one,
so the fix is the same shape: make the conversion a value function and hold it
to a table.

## The fix

`effectFieldText(String id, {int? amountMilli, int? radiusMilli, int? levels})`
is now a free function in `apps/or_app/lib/screens/editor_inspector_panel.dart`,
above the widget class. It returns the field names and the text they take, and
`_fillFieldFromValue` applies it. Two helpers state the two percentage units:
`_percentText` (milli, ÷10) and the new `_basisPercentText` (basis points, ÷100).

Making it free-standing is the whole point: the lane calls it directly.

## Proven red

`apps/or_app/test/inspector_effect_units_test.dart` holds every arm to its own
field's factor, using the defaults `crates/or_core/src/effect_catalog.rs`
actually ships, and names the field's unit in a table so a future arm cannot
invent a third factor silently.

Restoring `final pixels = _plainNumber((radiusMilli ?? 0) / 100);`:

```
Actual: {
  'gaussian_blur.blur': 'field reads "40" -> 40000 in the model, but the catalogue says 4000',
  'sharpen.sharpen_radius': 'field reads "20" -> 20000 in the model, but the catalogue says 2000',
  'glow.glow_radius': 'field reads "120" -> 120000 in the model, but the catalogue says 12000',
  'clarity.clarity_radius': 'field reads "240" -> 240000 in the model, but the catalogue says 24000',
  'pixelate.pixelate_size': 'field reads "120" -> 120000 in the model, but the catalogue says 12000',
}
```

and the second lane, which states the defect the way a person met it:

```
Expected: {'blur': '4'}
  Actual: {'blur': '40'}
```

Restoring `_percentText` for the basis-point arms reports the same five fields
from the other side (`glow.glow_amount` reads `500` for 5 000 basis points).
Both were restored to the fixed file after the run.

## Measured after the fix

- `flutter analyze --no-pub` → `No issues found! (ran in 68.3s)`.
- `flutter test` in `apps/or_app` → `00:43 +859: All tests passed! EXIT=0`.
- The lane itself, three cases: the factor table, the gaussian-blur statement,
  and an entry with no field of its own (a transition writes nothing).

## What this is not

- Not a change to the catalogue, the bridge or the model: the units the bridge
  ships are the units the model stores, and the lane reads the same defaults the
  renderer ships.
- Not a fix for the CLI's unit story. Every bare-number CLI flag is in the
  model's stored unit (`--blur-radius 8000` is 8 px), which is consistent and
  documented by `crates/or_cli/tests/semantic_cli.rs`; only the help text names
  units selectively.
- Not a claim that the panel's fields all agree today. The lane covers the arms
  the catalogue can reach; a field no catalogue entry writes is outside it.

## What to look for next

Any place a number crosses from the model into a label. The question to ask is
not "does this divide by something" but "does this divide by the same thing the
field multiplies by when it reads back" — and the way to keep that true is to
put the two factors in one table and let a lane compare them.

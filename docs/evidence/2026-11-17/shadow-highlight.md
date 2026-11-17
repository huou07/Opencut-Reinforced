# Lifting shadows without turning the picture grey

Part F of the mission asks for **lighting correction**: exposure, white balance,
temperature/tint, shadows/highlights, local contrast, highlight recovery,
low-light denoise, face-aware lighting, tone mapping. Most of that list already
exists as typed effects — `Exposure`, `Temperature`, `Tint`, `Contrast`,
`Vibrance`, `Sharpen` — and one item on it did not: **shadows and highlights**.

That gap is not cosmetic. None of the existing controls can do it:

- `Exposure` scales every channel by one factor, so it lifts a correctly-exposed
  picture and clips the rest.
- `Contrast` pushes everything away from the midpoint, so it buries the shadows
  further the moment it opens the highlights.
- `Brightness` adds a constant, which raises the black point — a dark picture
  turns grey and every shadow stays equally flat, just brighter.

## The control

`EffectReference::ShadowHighlight { lift_basis_points, recover_basis_points }`,
wire name `shadow_highlight`, two parameters each 0–10 000.

**Lift is a gamma, not an offset.** The exponent runs from 1.0 at 0 basis points
toward 0.5 at 10 000, so `v^gamma` raises the low end while leaving 0 at 0 and 255
at 255. That is what makes detail appear rather than haze: an offset raises the
black point and leaves the shadows flat.

**Recovery is a soft knee, not a clamp.** Values below 0.6 of the range pass
untouched; above it the span is compressed toward 1.0 by a factor that reaches
0.1× at full recovery. A clamp would flatten a near-white highlight into one
colour — the opposite of recovery — so the two are deliberately different
operations.

The lift runs first. A highlight roll changes the top of the range, and lifting
the shadows first means the lift cannot push a nearly-clipped value over the edge
and then measure it as clipped.

Alpha is never touched: transparency is not exposure, and lifting it would make a
composited layer leak.

## The lane that had to be rewritten

The first version of `a_lift_raises_the_shadows_without_raising_black` asserted
that a midtone's **absolute** gain is smaller than a shadow's. It failed with
`shadow 21, mid 29` — and the code was right; the assertion was wrong. A gamma
raises 16 → 37 (×2.31) but 128 → 157 (×1.23): the *proportional* gain is larger in
the shadows, while the *absolute* gain is larger in the middle simply because a
bigger number is being scaled. The lane now compares ratios. Measured in absolute
code values, a curve and a multiplier look the same direction; measured as a
ratio, they differ.

## Four mutants, four failures

Each claim was checked by breaking the implementation on purpose:

| mutation | lane that failed | output |
|---|---|---|
| lift applied as an offset (`value + 0.1 * lift`) | `a_lift_raises_the_shadows_without_raising_black` | `black must stay black, not become grey: left 15, right 0` |
| recovery applied as a clamp (`value = 1.0`) | `recovery_rolls_off_the_highlights_without_flattening_them` | `a near-white value must be pulled down, got 255` |
| the lift as a multiplier | `the_lift_is_a_curve_and_not_an_exposure_change` | shadow and mid gain the same ratio |
| alpha tone-mapped with RGB | `a_tone_map_leaves_alpha_alone` | alpha changes at some pixel |

The offset mutant is the valuable one: it is the implementation a hurried change
would reach for, it makes the dark end *brighter*, and the only thing that
separates it from a tone curve is that black moves.

## Surfaces

| surface | state |
|---|---|
| Domain | `EffectReference::ShadowHighlight`, `parameter_values`, `applies_anything` (both zero = a curve that maps every value to itself, so the entry is removable), `wire_name`, `from_wire_values` |
| Schema | `parameters()` returns the two specs, so the bounds live in one place and `or effects list --json` reports them |
| Renderer | `shadow_highlight_pixels` in `crates/or_render/src/lib.rs` |
| Catalogue | "Shadow and highlight", `colour` category, tags `shadow/shadow/highlight/recover/lift/tone/lowlight/dark/exposure` |
| CLI | `or timeline set-clip-visual --shadow-lift N --highlight-recover N`; either flag writes the effect and takes the other from the clip, the same rule sharpening follows |
| Bridge + inspector | `shadow_lift_basis_points`, `highlight_recover_basis_points`, `update_shadow_highlight`; a "Lift shadows (%) / Recover highlights (%)" pair under the effects block |
| Swatch | `or effects preview --id shadow_highlight` renders one through the export pass (verified: 320×180 PNG, 47 591 bytes) |

Real-file proof: `--shadow-lift 4000 --highlight-recover 3000` against a text clip
in `/tmp/ve-test/p.orproj` wrote
`[{"kind": "shadow_highlight", "value": {"lift_basis_points": 4000, "recover_basis_points": 3000}}]`
into the project, and `or effects list --query shadow` reports the two parameters
with their real bounds.

## What Part F still does not have

This is one control in a section that asks for much more, and saying so is part of
the evidence:

- **No face-aware or skin-aware anything.** There is no face detector in the tree,
  so skin smoothing, blemish reduction, face-region denoise and face-aware local
  lighting are all absent, not thinned. Adding them means a bundled model, a
  download path and a licence review — the machinery Part E needs too.
- **No local contrast / clarity control.** `Contrast` is global.
- **No low-light denoise.** `noise_reduction_decibels` is an audio control; there
  is no temporal or spatial video denoiser at all.
- **No highlight *data* recovery.** A clipped channel is gone; this rolls off what
  is nearly clipped. Recovering true clipped highlights needs more than 8 bits from
  the source, which the decode path does not carry.

## The panel crashed, and the analyzer said it was fine

The inspector's numeric controls are a `Map<String, TextEditingController>` of
about 45 entries, and each read is `_fields['name']!`. A key added to the widget
tree without a matching entry in `_visualFieldKeys` therefore compiles, analyzes
clean, and throws `Null check operator used on a null value` on **every build of
the panel**. That is exactly what this slice did at first: `flutter analyze` said
"No issues found!", and 28 widget lanes failed at once with the panel throwing
during build.

The fix was two lines in `_visualFieldKeys`. The lasting fix is a lane that cannot
be that quiet: `apps/or_app/test/inspector_field_registry_test.dart` parses
`editor_inspector_panel.dart`, collects every key read through `_fields[...]`, and
requires it to appear in one of the three `const _...FieldKeys` lists. Proven red
by deleting the two keys again — it names them:

```
these keys are read through `_fields[...]!` but are not in any key list, so
the panel throws a null-check error on build: {shadow_lift, highlight_recover}
```

A second assertion in the same file requires every entry in the numeric-range map
to name a declared field, so the two registries cannot drift apart in the other
direction either.

This is the third lane in the mission that exists because a green gate hid a real
defect (the other two: the durable-mirror lanes that could not fail on a rename,
and the fairness lane whose first draft passed with fairness disabled). The
pattern is the same each time — the check was on the wrong side of the thing that
varies.

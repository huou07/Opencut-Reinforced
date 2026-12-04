# Clarity: local contrast, and the three wrong claims its lanes made

Revision: after `5f4effe9`, macOS (Apple M5), 2026-11-18.

## Why this effect and not another

`docs/reference/capability-matrix.md` listed "local contrast" among the things Part F does
NOT have, and it is the one control every "make the footage read better" pass reaches for.
None of the existing effects can do it:

- **Contrast** is global: it pivots the whole picture around mid grey, so raising it
  crushes either the shadows or the highlights.
- **Sharpen** works at one pixel's radius and leaves halos.
- **Shadow/highlight** moves a value by where it SITS in the range, not by what surrounds
  it.

So `EffectReference::Clarity { amount_basis_points, radius_milli }` (wire `clarity`,
category Detail) subtracts a box average taken at a LARGE radius and adds the difference
back, scaled by the amount.

## The implementation

`clarity_pixels` in `crates/or_render/src/lib.rs`. Decisions worth keeping:

- **The average is taken over PREMULTIPLIED colour**, like every other blur in the file, so
  a transparent pixel inside the kernel does not drag the result toward black.
- **The difference is luminance, and one signed shift is added to R, G and B.** Three
  independent per-channel gains would push a coloured edge in three directions — a face's
  colour would drift. There is a lane for this, and it exists because a mutant survived
  without it (below).
- **Alpha is never touched.** Clarity changes how the picture reads, not what of it is
  there.
- **`amount = 0` is the exact identity**, because the difference is added to the ORIGINAL
  rather than replacing it.

## A real defect the lanes found

`let amount = amount_basis_points / 1_000.0` — basis points divide by TEN thousand, so
`--clarity 5000` became 5.0, five times the local difference. Every pixel saturated to 0 or
255, and a 3-tap kernel and a 65-tap kernel produced identical output. The tell was a lane
reporting `4320 vs 4320`. Fixed to `/ 10_000.0`; re-running the same lane now measures the
relation the code actually has.

## Three wrong claims, in order

Writing this lane was the lesson, and the evidence page records it because the wrong
versions looked reasonable:

1. **"A step edge gains separation WITHOUT overshoot."** The renderer disproved it:
   `clarity overshot at pixel 16: 0 outside 40..200`. Subtracting a box average at a wide
   radius leaves a piecewise-linear ramp whose near-edge difference is proportional to the
   edge amplitude, so a 40 -> 200 step at amount 1.0 moves pixels by +-80 and clamps.
   **The claim was wrong, not the code.** The lane now asserts bounded movement
   (≤ amount × amplitude) and that the flat sides are untouched.
2. **"A soft gradient is left alone"** — failed `58 of 128 pixels changed`, all of them
   within one radius of the row's ends, where the averaging window is clipped by the border
   and the average is therefore not the pixel's own value. The margin belongs in the
   MEASUREMENT, not in a looser threshold: the lane now measures the interior only and
   requires zero change.
3. **"A small radius moves fine stripes LESS than a wide one"** — failed `4320 vs 4320`,
   which is what exposed the unit defect. Once the code was right the relation inverted,
   and the lane now says what is true: at a 3-tap radius the average of `60,180,60` is 140
   so an even pixel sits 80 below its neighbourhood, while at 65 taps the average is the
   pattern's mean (120) and it sits only 60 below. **A one-pixel pattern is detail to a
   small kernel and texture to a wide one**, which is exactly why the radius is a control.

## A mutant that survived, and what that cost

Replacing the luminance shift with three per-channel gains left **all five lanes green**,
because every fixture was grey — where the three channels are equal and the two
implementations agree. A claim in a comment ("colour is touched but not hue") with no lane
is a claim nobody has checked.

The first strengthened lane also failed to kill it: it sampled only pixels FAR from the
edge, where the local difference is zero. Sampling the pixels that actually moved
(30, 31, 32, 33) does kill it:

```
clarity must not change a pixel's colour spread: pixel 30 80 -> 116. Moving R, G and B
by one shift preserves it; three independent per-channel gains do not.
```

## Lanes (6, `crates/or_render/tests/clarity.rs`)

`a_flat_picture_is_left_alone` · `an_edge_gains_separation_and_the_movement_is_bounded` ·
`a_soft_gradient_is_not_a_subject` · `zero_amount_changes_nothing_and_alpha_survives` ·
`the_radius_decides_what_counts_as_local` · `a_coloured_edge_keeps_its_hue`.

Two mutants proven red: the unit defect (`4320 vs 4320`) and the per-channel gain
(`80 -> 116`).

## Surfaces

- **Core**: the variant, `parameters()`, `parameter_values()`, `applies_anything()`,
  `from_wire_values`, `wire_name`, and a catalogue entry with tags
  clarity/local/contrast/texture/depth/strength.
- **CLI**: `or timeline set-clip-visual --clarity BASIS_POINTS --clarity-radius MILLI_PX`;
  either flag writes the effect and keeps the other from the clip. Proven on a real
  project: `[{'kind': 'clarity', 'value': {'amount_basis_points': 4000, 'radius_milli':
  24000}}]`, and `--clarity 0` removes the entry rather than leaving a no-op.
- **Effect preview**: `or effects preview --id clarity --output swatch.png` renders a real
  320×180 PNG.
- **Bridge + Dart + inspector**: `clarity_amount_basis_points`, `clarity_radius_milli`,
  `update_clarity`; kind code 19; `ProjectTimelineEffectKind.clarity`; an inspector pair
  "Clarity (%) / Clarity radius (px)" with keys `clarity_amount` / `clarity_radius`.
- **One search lane corrected, not the code**: `search("  CONTRAST ")` returned TWO entries
  once Clarity was tagged "contrast", and the lane asserted exactly one. "contrast" is a
  true tag for an effect that raises LOCAL contrast, so the count was the wrong assertion;
  it now requires the query to find the effect and to narrow the catalogue. This is the
  third time in this mission a list-length assertion had to become a property assertion.

## A defect this round uncovered, one release old

Adding kind 19 to the bridge broke
`every_kind_the_writer_knows_is_appended_by_the_loop` with:

```
the table has [1, 2, 3, ... 17] but LAST_EFFECT_KIND is 19
```

Two things were wrong, and the second is the serious one:

1. The table that lane checks was **three codes short**: it ended at Grain, so kinds 18
   (`ShadowHighlight`) and 19 (Clarity) were never listed.
2. `const LAST_EFFECT_KIND` was **still 17 on `db5ca8fa`**, while `effect_kind_code` already
   mapped `ShadowHighlight => 18`. The loop `for kind in 1..=LAST_EFFECT_KIND` is what
   turns an inspector field into a project effect, so **a shadow/highlight set from the
   inspector could not land in a project at all** — the exact "Apply did nothing" failure
   the lane's own doc comment names.

Why the lane missed it: it compared the table's LENGTH with the constant. When the table
and the constant are wrong together — which is exactly what happens when one is updated
from the other — the assertion agrees with itself.

The lane now asserts, BEFORE the count, that the highest code in its table IS
`LAST_EFFECT_KIND`, which needs no constant to be right about the table, and that the codes
are contiguous from 1. Proven red by restoring `LAST_EFFECT_KIND = 17`:

```
the highest kind code in this table must BE LAST_EFFECT_KIND, or the loop that appends a
new effect stops short of a kind the writer knows
```

## What this is not

- **Not a substitute for shadow/highlight.** Clarity raises local difference and can darken
  a shadow; the curve moves values by position. A picture that needs both wants both.
- **Not face-aware.** There is no face detector in the tree, so nothing here knows where a
  person's skin is.
- **No GPU path.** Like every effect in this renderer it runs on the CPU; the adjustment
  layer route exists, the shader does not.

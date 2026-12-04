# Corners that are not a rectangle: the pin, four ways it is refused

Date: 2026-11-24
Status: CONFIRMED, implemented, measured on the GPU path
Owner surface: `crates/or_core/src/timeline.rs` (`Corner`, `CornerPin`),
`crates/or_render/src/lib.rs` (`LAYER_SETTINGS_BYTES`, both vertex stages),
`apps/or_app/lib/screens/viewer_corner_pin_overlay.dart`

## What was missing, and why it was not a transform

`docs/reference/capability-matrix.md` carried `| Corner pin / perspective |
**MISSING** | — | |`. Every other geometric capability on that page could be
built out of the transform the compositor already had: position, scale,
rotation, anchor, crop, and a mask that follows all of them. A pin cannot. A
transform maps a rectangle onto a rectangle — that is what a rotation and two
scales are — and a pin exists precisely to say that the four corners need not
form one. It is how a flat picture is put on a screen that leans away from the
camera, which is the one compositing trick a flat transform provably cannot do.

The obvious shortcut was to pretend a pin is a scale plus a skew and reuse the
existing four-float vertex path. It would have produced a parallelogram. Every
test that checks a leaning screen would have passed; every test that checks the
far edge being *shorter* than the near one would have failed, because a
parallelogram cannot have that.

## The decision, and the one the ADR had wrong

`docs/adr/0016-compositing-primitives-on-the-layer-uniform.md` recorded that the
layer uniform had grown from 64 to 128 bytes and that **"two slots remain
free"**. That sentence was false when it was written and this work is what
proved it. The 128 bytes held twenty-eight scalars — `x/500`, `-y/500`, the two
scales, the angle, the anchor, the aspect, four crop values, opacity, the blend
code, four mask-rect and four mask-param values, four chroma and four key-param
values — plus exactly four never written. Six free scalars, not two free vec4s.

So the pin needed either a second binding or a longer uniform. A second binding
is a second buffer, a second bind-group layout and a second constructor on both
the RGBA and the NV12 path, for eight floats whose two call sites already have
every other value in hand. The uniform grew to **160 bytes**
(`LAYER_SETTINGS_BYTES`), and both layouts already declare `min_binding_size:
None`, so no descriptor changed. The ADR now carries the correction and the
sentence "**The next layer property that is not a scalar needs its own plan;
there is no free slot left.**"

## The arithmetic, and where it runs

`CornerPin::homography()` is Heckbert's unit-square-to-quadrilateral solve, in
`f64`, eight divides per layer — not per pixel. It is on the CPU for two
reasons: the cost is per layer rather than per fragment, and the result can be
tested against the corners it claims to carry
(`a_homography_carries_each_corner_onto_its_own_point` checks three pins,
including one with corners at −1 200 and 12 600 basis points, at 1e-4).

The uniform carries it as two `vec4<f32>`s — `[a, b, c, g]` and `[d, e, f, h]`,
where the mapped coordinate is `(a·u + b·v + c) / (g·u + h·v + 1)` — and the
vertex stage applies it to the corner's own `uv` **before** the transform chain,
so a pin and a mask on one clip describe the same space. The stage then writes
the denominator into the clip-space `w`:

```wgsl
let weight = max(pin_denominator, 0.000001);
output.position = vec4<f32>(
    (anchor + rotated / aspect_scale + settings.translation_scale.xy) * weight,
    0.0,
    weight,
);
```

That line is the whole reason a pin works rather than approximately works. The
rasteriser interpolates as `sum(t_i · a_i / w_i) / sum(t_i / w_i)`, which
reproduces a projective map only when `w` is the denominator at each vertex; with
`w = 1` the two triangles would each be interpolated affinely and the picture
would bend along the diagonal between them. The identity homography leaves the
denominator at 1, so an unpinned layer takes byte-for-byte the arithmetic it took
before — the primitive costs a `Normal`, unpinned layer nothing.

## Four ways a bad pin is refused

A quad whose corners fold or collapse has no projective transform to the unit
square: the denominator vanishes and the matrix is not invertible. Storing one
would not fail at the panel, it would fail on the *next project load*, when
`is_valid_for_duration` walks the clip and the whole file is rejected. So the
refusal is stated at four separate surfaces, and each has a lane:

1. **The core validator** — `a_stored_pin_is_validated_with_the_clip_that_carries_it`
   and `a_pin_with_a_collapsed_corner_is_refused_rather_than_drawn` (collinear
   top edge, folded quad, a corner past `MAX_BASIS_POINTS`).
2. **The bridge write guard** — `a_folded_pin_is_refused_when_it_is_written`
   expects `error.code == "INVALID_CORNER_PIN"`, and
   `an_adjustment_layer_refuses_a_pin_it_could_not_use` refuses a pin on a layer
   with no picture to warp.
3. **The viewer overlay** — `_publish` returns without publishing when
   `!next.isValid`, so a drag that would fold the quad stops dead instead of
   sliding to a place the engine rejects (`a drag that would fold the quad
   commits nothing`).
4. **The CLI** — `--corner-pin` refuses `"corners must form a quad that does not
   cross or fold"` with exit 2
   (`headless_corner_pins_are_written_refused_and_cleared`).

A fifth refusal is quieter and worth naming: a pin that lands exactly on the
frame is stored as **absent**. `a_pin_that_lands_on_the_frame_is_stored_as_no_pin`
holds that, and it is why the inspector's eight fields return `null` for an
identity pin — the same value the engine stores and the same thing the "no pin"
chip means. Without it a project would fill with eight numbers that say "the
frame as shot" in long form, and every one of them would have to be re-validated
on load.

## The measured part

`cargo test -p or_render --test corner_pin --locked` → **4 passed; 0 failed**,
0.12 s (32×32 RGBA, composited over an opaque layer so the four corners are
readable as colours):

| lane | what it pins |
|---|---|
| `an_identity_pin_leaves_the_picture_where_it_was` | `homography() == [1,0,0,0,1,0,0,0]`, and RED at all four corners and the centre |
| `a_trapezoid_narrows_the_far_edge_and_keeps_the_near_one` | BLUE at (2,1) and (29,1) — where a parallelogram would still be RED — RED at the centre of that row, and RED across the untouched bottom row |
| `one_moved_corner_slants_the_edge_it_belongs_to` | `bottom_left` at (2 500, 7 500): RED at (0,0), BLUE at (0,30), RED at (29,30) |
| `a_pin_that_cannot_be_solved_falls_back_to_the_unpinned_picture` | `homography() == None` and the frame undrawn by the layer, rather than a NaN-poisoned quad |

The second row is the one that distinguishes a pin from a shear. It fails on any
implementation that maps the unit square affinely, which was the shortcut this
work refused.

`cargo test -p or_app_bridge --locked --lib -- pin` → 6 passed;
`-- visual_write_tests` → 9 passed;
`cargo test -p or_core --locked --lib -- pin` → 8 passed;
`cargo test -p or_render --locked --test masks` → 6 passed (no regression);
`flutter test --no-pub test/viewer_corner_pin_overlay_test.dart` → **+13: All
tests passed!**; `flutter test --no-pub test/widget_test.dart --plain-name "a
corner typed into the inspector is a pin the file keeps"` → **+1: All tests
passed!**

That last lane exists because the row's class is `EXISTING_GOOD`, which the
matrix defines as "works end to end, has tests, **and the GUI exposes it**". The
overlay lanes prove the picture path; they say nothing about the inspector, and a
section that renders eight percent fields but never sets `updateCornerPin` would
look finished and write nothing — the same class of defect as
`docs/evidence/2026-11-18/chorus.md`. So the lane drives the panel the way a
person does: the chip, two typed corners, Apply, then the settings object the
gateway received. It reads `updateCornerPin: true`,
`topLeft.xBasisPoints == 2500`, `topLeft.yBasisPoints == 0` (only X was typed, so
Y keeps the frame's value) and `topRight.xBasisPoints == 7500`; the second half
clicks `inspector-corner-pin-none` and asserts the next Apply sends `cornerPin:
null`. `_scrollInspectorTo` walks the list from the top before the second half,
because a write rebuilds the panel and resets the scroll position.

## A defect the widget lanes caught

The overlay's corner drag originally set the dragged corner to the pointer's
**absolute** position. The lane failed with `Expected: a numeric value within
<40> of <1000> Actual: <1125>`, and the reason is the feature's own geometry: a
corner may sit outside the frame, so its handle is clamped inside the viewer to
stay reachable (`_clampTo`), and the handle's centre is therefore not the
corner's centre. Setting the corner to the pointer meant "snap the corner onto
the handle by however far it was clamped" — at 8 px of inset on a 640 px layer,
125 basis points, and much more for a corner well off-screen. The arm now
measures `uv - startUv` from the corner the gesture grabbed. The interior lane
had the same mistake in its *expectation* and was corrected the same way: every
corner shifts by the same delta from its own place, not onto a shared target.

This is the second time in this repository that a drag was written as "put it
where the pointer is" and had to become "move it by what the pointer moved"
(`docs/evidence/2026-11-24/automation-drawn-not-typed.md` records the first).
Both are the same root cause: a control whose handle is a proxy for a value that
may not be on screen.

## Scope of the claim

- The pin is **static per clip**. Its four corners are not keyframe channels, so
  a pin does not follow a moving subject; animating the placement is named as
  the remaining gap on the matrix row, alongside snapping a corner to a feature
  in the picture (which belongs to the motion-tracking row, not this one).
- **Measured on Debian only** for the GPU lanes — `or_render`'s tests need a
  device and this host runs them through Mesa software GL. The widget, CLI,
  core and bridge lanes are host-independent. The three-host gate for this
  commit covers build, clippy, format and the Flutter suite on macOS and
  Windows; the GPU lane is Debian's.
- The pin does not interact with the **blend** shader's backdrop copy, and does
  not need to: the pin changes where a layer's vertices land, and the blend
  changes what is done with the fragments that land there.

## The transferable part

Three things carried over from earlier work and one is new.

- **A layer property belongs in the uniform, not in the effect stack** — the
  rule ADR 0016 set, honoured here for a fourth primitive.
- **A refusal belongs where it can be stated, not only where it is noticed.**
  The core, the bridge, the viewer and the CLI each refuse a folded quad, and
  the editor's own list of what a drag may do is the fourth copy of the same
  rule *on purpose*: a drag that silently produced an unstoreable value would
  look like the pointer had stopped working.
- **Identity must be the cheap path.** The identity homography is a matrix, not
  a branch, so nothing in the shader tests for it and `clip_covers_output` can
  still hand an unpinned layer the direct decode.
- **New here:** a projective map needs the `w` row carried through the vertex
  stage, or the picture bends along the triangle seam. If a future primitive is
  projective, this is the trap to check first.

# 2026-11-13 — preview/export parity defects and the edit arithmetic they exposed

Last reviewed: 2026-11-13

Scope: one session's work on top of `1bfd72e4`, on the local macOS host with
`ssh debian` and `ssh win11` both reachable. This page records what was measured,
what was changed, and the two things that were deliberately *not* changed. The
durable rules live in the specs; this is the receipt.

## Why this session exists

The mission checkpoint at `1bfd72e4` listed five open items. Two were engineering
gaps this pass could close — effect/transition preview-export parity had no
automated check, and the spatial effects had no stage cost — and one was a product
decision that must not be guessed. All three were addressed, and the audit that
went looking for parity gaps found two more defects of its own: a second authored
length that ignored the canvas, and a timeline arithmetic bug that had nothing to
do with rendering at all.

## Defects found and fixed

### 1. A blur dimmed the picture (`c29dc0b6`)

`box_blur_axis` averaged straight-alpha RGBA. Every fully transparent neighbour
inside the kernel therefore contributed RGB 0 and pulled the average toward black,
then the result was multiplied by the averaged alpha — which is not the same thing
as averaging premultiplied colour.

Measured with a white glyph at 96 pt in a 320×120 canvas, blurred at
`radius_milli: 8_000` over black: **55.6 % of its luminance survived**
(1 189 017 → 661 119) and its peak fell from 255 to 189.7. The correct
premultiplied answer is 1 189 715. A 9×1 opaque white pixel at radius 2 came back
as `51,51,51,51` neighbours instead of white at low alpha.

The fix premultiplies, blurs, and divides back out once. Two tests fail without it:
`a_blur_conserves_a_white_glyphs_energy_instead_of_dimming_it` (which reported
"a blur lost light: 255.0 before against 51.0 after (-80.0 %)") and
`a_blur_leaves_a_transparent_hole_transparent` (which reported `[170, 0, 0, 170]`).
Both preview and export blend this function's output, so the dim reached the file
as well as the viewer — which is exactly what R16 forbids.

The same commit made the blur **1.8× faster**: 50.2 ms → 27.6 ms per 1080p frame
on the local M5. The prefix-sum implementation walked a column at a time in its
vertical pass, striding 7 680 bytes between consecutive samples. A running sum per
line advances one sample between pixels and keeps both passes sequential. Output
is byte-identical, checked against a from-scratch separable reference at radii
1, 2, 5 and 12 (`the_sliding_window_blur_equals_a_direct_sum_over_the_same_window`).

### 2. Type size ignored the render canvas (`c29dc0b6`)

`text.rs` computed `size_milli_points / 1000 * (4/3)` with no reference to the
composition, so a point was 4/3 pixels in every canvas. The ink box for one title
was **381×47 px regardless of canvas size**: 4.352 % of a 1080p frame's height,
6.528 % of 720p, 9.792 % of 480p, 2.176 % of 4K.

The user-visible consequence: a 4K project's preview (capped at 1920 wide) drew
every title at exactly **2.000×** its exported size — 0.04352 of frame height
against 0.02176. Any export at a reduced short side inflated it the same way. The
Flutter overlay already scaled by `display.width / canvasWidth`, so the renderer
was the side that disagreed with the UI, not the other way round.

The rasteriser now takes a `TextLayerScale`, the composition renderer passes
`render_width / canvas_width`, and the scale is part of the text cache key so a
preview raster and an export raster cannot be confused. The invariant is spec
R11 and the acceptance criteria are AC9/AC10 in
[the renderer spec](../../specs/components/renderer/spec.md). Without the fix the
test reports "0.0435 of the frame at 1920 against 0.0870 at 960".

### 3. Split, trim and slip ignored the clip's rate and direction (`ecd2379a`)

Found while checking whether the reversed-clip flag reached the audio path, not
while rendering. A media clip's `source_range` is **source** time while a timeline
split or trim is expressed in **timeline** time, and the two are the identity only
at 1× forward. Three helpers — `split_content`, `trim_content_start`,
`trim_content_end` — added timeline durations straight into the source range.

What that did:

- **A 2× clip could not be split or trimmed at all.** The halves' source durations
  no longer summed to the original range, so the clip invariant rejected the
  result and the command returned `InvalidArguments` at a legal edit point. Both
  new tests failed with exactly that before the fix.
- **A reversed clip split gave both halves the same footage** in the same order,
  because the right half's start was computed by walking forward.
- **Both trim helpers reset `reversed` and `frozen` to false**, so trimming a
  reversed clip silently turned it forward.

`split_content` now converts each half through `playback_rate`; reversing gives the
left half the source tail and the right half the head, because a reversed clip
walks backwards. The trim helpers convert the same way and carry `reversed` and
`frozen` through. `apply_timeline_clip_slip` previously routed through
`trim_content_start`, which is wrong for a slip — a slip moves the source window
while the timeline span stays — so it now has its own `slip_content`. A frozen
clip holds one source time and neither half advances it.

The 1×-forward behaviour is unchanged, which the existing partition test still
pins, and the general rule is now editing-spec AC2.

### 4. A blur radius ignored the canvas (`1ae9f661`)

Same root cause as the type scale, found by asking the question the type fix
raised: *which other authored quantity is a length?* A blur radius is a distance
across the picture, but `radius_milli` was taken as a raw pixel count, so the
kernel kept its size while the frame shrank.

Measured on a hard vertical edge, mid-tone pixel count as the ramp length:

| radius | canvas | ramp | share of frame width |
|---|---|---|---|
| 4 000 | 320×180 | 8 px | 2.50 % |
| 4 000 | 160×90 | 8 px | **5.00 %** |
| 8 000 | 320×180 | 16 px | 5.00 % |
| 8 000 | 160×90 | 16 px | **10.00 %** |
| 16 000 | 320×180 | 30 px | 9.38 % |
| 16 000 | 160×90 | 30 px | **18.75 %** |

The absolute pixel count is constant, so the relative softness exactly doubles when
the canvas halves. A 4K project previewed at 1920 — the viewer's cap — was
previewing a blur half as strong, relative to the frame, as the export it
represented.

`RenderScale` (renamed from `TextLayerScale`) now carries the one fact both
quantities need, and `scale_milli` converts a composition length into canvas
pixels in integer maths. `process_visual_rgba_scaled` applies it;
`process_visual_rgba` delegates at unity, which is why no export that renders at
the composition's own size moved a byte.

The two call sites are deliberately different. A text layer is rasterised straight
into the render canvas, so it uses the canvas ratio. A decoded video frame is
*not* the canvas — a source larger than the canvas keeps its own pixel size and the
layer shader scales it afterwards — so the frame's descriptor decides the scale.
Passing the canvas ratio there would have sized a blur by a surface it was never
applied to, which is the same class of mistake in a new place.

### 5. Preview/export parity for effects and transitions had no check

The checkpoint named this as the largest open gap: the compositor parity lane
compares the two *output layouts* of one composition, so a wrong picture rendered
twice stays consistent and passes. `crates/or_render/tests/effect_golden_frames.rs`
now pins the picture itself as exact bytes for a four-pixel source, and separates
three comparisons that were previously one vague "pixel difference" idea:

| Comparison | Requirement |
|---|---|
| An effect run twice, or preview vs export of the effect's arithmetic | **bit-exact** — integer 8-bit maths has no rounding freedom |
| RGBA readback vs NV12 readback | PSNR ≥30 dB, centroid ≤0.5 px, black stays black — 4:2:0 chroma is lossy by construction |
| One composition at two canvas sizes | equal share of the frame; resampling changes pixels but must not change the picture's shape |

Observed: plain composition **62.60 dB**, effected composition **55.40 dB** on
Metal. Both are far above the floor, so the floor is not consuming slack, and no
adapter gets a relative tolerance.

## Measurements taken

Effect stage cost, local M5, one 1080p RGBA frame from a real rasterised title
(`compose_stage_cost.rs::visual_effect_stage_cost`):

| row | ms | note |
|---|---|---|
| copy | 0.405 | the floor: a pass with no effect |
| brightness | 3.064 | |
| contrast | 3.473 | |
| saturation | 3.785 | |
| blur 8 px | 27.560 | 50.154 before the rewrite |
| blur 64 px | 27.962 | flat: the pass count is radius-independent |
| blur 128 px | 28.294 | |
| all four | 36.701 | 59.123 before the rewrite |

A blur is ~70× a colour grade and is the only effect needing its own budget; the
colour effects sit inside a frame's decode cost. Debian and Windows stage rows are
**not** measured, so no cross-host claim is made.

## Deliberately not changed

**Reversed clip audio.** `timeline set-clip-playback --reversed true` is described
as flipping "direction for video and audio", the video path honours it, and
`AudioClip` has no `reversed` field — so a reversed clip plays its picture
backwards over forwards audio. Three options, their costs, an illustrated
before/after table and a recommendation are written out in
[effects-audio spec, Open decisions](../../specs/features/effects-audio/spec.md).
It stays un-implemented because which one ships changes what users get, and the
page presents it for the owner rather than choosing for them. Acceptance criterion
AC13 is intentionally without a test until that happens: a test now would encode a
guess as a contract.

**Transition parity — closed later in the same session.** A transition's own
arithmetic is now pinned byte for byte (`effect_golden_frames.rs`), and the
tolerance table the checkpoint asked for is written in
[the renderer spec](../../specs/components/renderer/spec.md#what-each-tolerance-covers),
which separates the bit-exact claims from the one 4:2:0 layout floor. What is still
a product decision is narrower than it was: which *classes* of effect may carry a
tolerance at all, once an effect exists whose two paths cannot be identical. The
30 dB / 0.5 px floor applies until then and is not lowered.

## Limits of this page

The stage rows are macOS-only. The parity tests skip themselves with a printed
message when no wgpu adapter is available, so a host without one records nothing
rather than passing. The Windows SIMD A/B and the Debian audio verification are
separate pages; neither is claimed here.

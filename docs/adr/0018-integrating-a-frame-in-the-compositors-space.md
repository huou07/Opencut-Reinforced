# 0018 — A shutter integrates in the compositor's own space, premultiplied

Status: Implemented (sequence shutter, 2026-11-26)

Date: 2026-11-26

## Context

Capability-matrix row 55 said temporal accumulation needed "a decoder contract
that survives cuts, freezes and speed ramps". That difficulty is an artefact of
blending already-decoded frames. The renderer already resolves cuts, holds,
reverse, freeze and non-unit `playback_rate` **per time**, so re-rendering the
PROGRAM at sub-frame times needs no new decode path at all. The feature became
reachable the moment it was framed as "render the programme several times over a
window" instead of "blend N decoded pictures".

What that leaves is a question the framing does not answer: in WHAT space are the
samples averaged, and in what order do colour and coverage combine?

Both answers had a defensible opposite, and both are invisible in a passing test
of a still frame, so neither could be left to whoever wrote the loop.

## Decision

- A frame is integrated over a window **centred** on its presentation time:
  half the shutter before, half after. `sample_count` comes from the width (one
  at zero, otherwise `ceil(bp × 12 / 10 000)` floored at two) and is FIXED, not
  adaptive — the same rule as `CURVE_SUBDIVISIONS`, because preview and export
  must agree on one scene by construction rather than by tolerance.
- The window is intersected with the programme: a sample before zero or past the
  content end is not taken, and the frame's own instant is always taken. Sampling
  outside the timeline would mean inventing black, which darkens the first and
  last frame of every delivery.
- Samples are summed **premultiplied by their coverage** and divided out at the
  end (`sum(colour × alpha) / sum(alpha)`, with coverage `sum(alpha) / count`).
  A pixel absent from one sample must not contribute colour to a pixel present in
  another: a straight mean of "absent" (0,0,0 at alpha 0) and "white at full
  coverage" gives mid grey at full coverage, when the honest answer is white at
  half coverage.
- The average is taken in the **compositor's own encoded space**, i.e. on the
  `Rgba8Unorm` values the layer shader already blends. It is NOT linearised.
- One implementation serves preview and export (`render_integrated` in
  `crates/or_app_bridge/src/preview.rs`), and the NV12 delivery path converts the
  finished average once through `RenderDevice::nv12_from_pixels`. Planes are
  never averaged: chroma is subsampled, so a plane-wise mean moves colour in a
  way an RGBA average does not.

## Why the encoded space, when linear light is usually right

Linear-light integration is correct for adding light, and it is what a
photographic pipeline does. The cost here is not accuracy in the abstract — it is
**agreement with the renderer's own edges**.

The layer shader blends `Rgba8Unorm` values:

```wgsl
return vec4<f32>(blended, 1.0) * layer.a + base * (1.0 - layer.a);
```

so every partially covered pixel this renderer has ever produced is a
blend of encoded values. A moving white edge smeared over eight instants reads
**128** at 50 % coverage under that rule. Integrating the same eight instants in
linear light and converting back reads about **188** — a visibly brighter smear
than the antialiasing of the very same edge one frame earlier. A shutter that
disagreed with the compositor's own antialiasing would look like a halo, and the
disagreement would grow with the width of the shutter, which is the axis a person
turning the control moves.

Two rules for one picture is the defect this codebase refuses elsewhere (one
timeline evaluation, one compositor, one text rasteriser). So the shutter obeys
the compositor's rule and says so, rather than being locally more correct and
globally inconsistent.

If the compositor ever moves to a linear-light target — a real change of the
`Rgba8Unorm` format and a shader that converts in and out — the shutter must move
with it in the same change. That is the condition under which this decision is
revisited, and it is recorded here so the coupling is visible.

## Rejected alternatives

- **Average the decoded frames the exporter already has.** Cheapest, and what the
  matrix row assumed. It needs a decoder contract per cut, hold, freeze and speed
  ramp — a second timeline evaluation, and the exact place the two would drift.
- **Adaptive sampling to a tolerance.** Better use of the budget for a still
  frame and a worse one for a moving edge; and the preview and the export would
  choose different sample counts for the same scene, which breaks parity by
  construction.
- **Average NV12 planes.** Luma averaging is nearly right and chroma is
  subsampled, so a red subject crossing a blue field smears to a colour neither
  frame had. Converting the finished RGBA average reuses the one conversion every
  other NV12 frame already goes through.
- **Average straight (non-premultiplied) RGBA, and keep alpha a plain mean.**
  Turns "absent in one sample, white in another" into grey at full coverage, and
  breaks the transparent-delivery path that `--transparent-background` exists to
  serve.
- **A per-clip shutter.** A shutter is a property of the camera a programme was
  shot on, not of a cut inside it. Per-clip would also make the cost of a frame
  depend on which clips overlap it, so a crossfade would be integrated twice as
  widely as the shots it joins.

## Consequences

- `ShutterInterval` is `u16` basis points, bounded at `30 000` (three frame
  intervals) and **refused** past the bound rather than clamped, because a
  narrowed shutter makes the picture disagree with the value somebody asked for.
  Cost is linear in `sample_count`, which the bound also bounds.
- A closed shutter takes a single sample and is byte-identical to
  `render_with_background`, so every project that never sets one is unaffected —
  the lane asserts the bytes, not the intent.
- The `Integrated` accumulator holds `u32` per channel: the largest term is
  `255 × 255 × 36 = 2 340 900`, a third of what fits, and halving the words
  matters at sixteen bytes per pixel of 1080p.
- `or_render` gained one public wrapper, `RenderDevice::nv12_from_pixels`, so the
  bridge converts an average with the device's own conversion instead of growing
  a second RGBA→NV12 implementation that could convert the same picture
  differently from every other frame.

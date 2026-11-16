# Adjustment layers: the scope, and why it was not landed this round

Last reviewed: 2026-11-16
Status: **DESIGN RECORDED, NOT IMPLEMENTED.** No behaviour changed.

## What exists, and what does not

A clip grades **its own pixels** and then composites over what is beneath it. That
is not an adjustment layer. An adjustment layer has no picture of its own: its
effect stack, curves, wheels, lookup table, mask and opacity shape everything
composited **below** it, and it contributes no image of its own.

The difference is scope, not arithmetic: the same shader chain runs, but over a
composite of the layers underneath instead of over a decoded frame. The capability
matrix therefore reads `Adjustment layers — PARTIAL`.

## The mechanism, decided

An adjustment layer splits the layer stack into **ordered segments**:

1. Layers below the adjustment layer composite into one picture.
2. That picture is graded by the adjustment layer's own chain
   (effects → curves → wheels → lookup table), with its mask and opacity shaping
   the *result*, and no source of its own.
3. The graded picture becomes the backdrop for the layers above.

This needs three things the compositor does not currently do in one call:
compositing to an intermediate target and then **grading that target** rather than
a decoded frame. `crates/or_render/src/lib.rs` already owns everything needed to
build it — `checkout_target`/`return_target` pool the intermediate, `compose_into`
draws a stack into any view, `readback_texture` reads it back, and
`process_visual_rgba_fully_graded` grades RGBA pixels — so the work is a second
compose pass with a graded backdrop, not a new renderer.

The cheap wrong version is to read the backdrop back to the CPU, grade it, and
upload it again. That costs two full-frame transfers per adjustment layer per
frame; it is the shape the earlier measured decisions (per-layer uniform allocation,
per-frame target texture) already rejected for being inside a rounding error only
because their frames were small. It must be measured before being chosen.

## Step 1 is done: the two shapes, measured

`crates/or_render/tests/adjustment_cost.rs` measures both shapes at 1920×1080 on
M5/Metal, median of 20 runs after 3 warm-ups, on a two-layer RGBA stack:

| shape | cost | per adjustment layer per frame |
|---|---|---|
| composite only (no adjustment) | **3.98 ms** | — |
| backdrop through the CPU (readback → grade → re-upload) | **35.18 ms** | **+31.20 ms** |
| backdrop on the GPU (a second compose of the same stack) | **3.98 ms** | **≈ +4 ms** |

The CPU shape is **eight times** the price of a whole composite. At 1080p/30 fps a
31 ms surcharge is the entire frame budget, so the shape is not a trade-off — it is
unusable for preview. The lane prints rather than asserting a threshold, because a
threshold here would be a number chosen to fit whichever machine answered.

**Decision: the GPU shape.** An adjustment layer becomes a second compose pass with
a graded backdrop, which needs one new thing the renderer does not have — a fragment
shader that applies the grade to a *texture* instead of to CPU pixels. Today
`process_visual_rgba_fully_graded` is the only implementation of effects → curves →
wheels → table, and it runs on a `&mut [u8]`.

## Why it was not landed this round

The slice needs a data field, a renderer change with a parity lane, serialisation
that keeps older projects byte-identical, a CLI verb, bridge plumbing, an inspector
control, a journey, and a spec requirement with a test mapping. Landing the
**field** without the rest is precisely the failure mode the mission names: a
control that looks implemented and is not. The field was written, the renderer
change was not, and the field was reverted rather than left in the tree.

Nothing in the repository claims adjustment layers work. The matrix row and
priority 2 still read `PARTIAL` with this reason.

## What the next attempt should do first

1. ~~Measure the two candidate shapes on M5.~~ **Done** — see above; the CPU shape
   is 8× the cost of a composite and is not viable for preview. Recorded in
   `docs/reference/quality.md`.
1a. Write the GPU grade pass: a fragment shader that reads the pooled backdrop
   texture and applies the same chain the CPU implementation applies. The parity
   lane then compares the two implementations on real pixels, which is what makes
   the shader a second implementation of one contract rather than a second
   definition of it.
2. Add `VisualSettings.adjustment: bool` with `skip_serializing_if`, so an older
   project reserialises byte-identically.
3. Add the parity lane: an adjustment layer over a known two-tone backdrop must
   change exactly the pixels its mask covers, in **both** output layouts.
4. Prove it can fail — an adjustment layer that grades only itself leaves the
   backdrop untouched, which is the current behaviour and must fail the lane.

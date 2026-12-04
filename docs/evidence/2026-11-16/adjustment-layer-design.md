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

## Correction, 2026-11-16: the measurement below was taken in a debug build

The first measurement reported the CPU shape at **+31.20 ms per adjustment layer per
frame** against a 3.98 ms composite and concluded "8× a whole composite, not a
trade-off, unusable for preview". Re-measuring in a **release** build reverses it:

| Shape | Debug | Release (three runs) |
|---|---|---|
| a no-op grade over a standing 1080p buffer | 25.50 ms | **0.21 / 0.24 / 0.25 ms** |
| composite of the stack | 3.59–5.27 ms | 3.57–5.57 ms |
| CPU backdrop (readback → grade → upload → composite) | 33.5–35.2 ms | **7.04 / 7.04 / 8.04 ms** |
| delta per adjustment layer per frame | 28–32 ms | **3.13 / 3.13 / 4.47 ms** |
| an extra GPU compose of the same stack | 3.59–5.27 ms | 3.57–5.57 ms |

The 100× gap is the grade's per-pixel arithmetic: `Vec<u8>` loops over 2 073 600
pixels are exactly the shape a debug build does not optimise. The composite is
unaffected because it is GPU work.

**The shape decision therefore changes.** In release the CPU shape costs
3.1–4.5 ms and the GPU shape costs 3.6–5.6 ms — the same amount, and the CPU shape
is the one whose grading arithmetic **already exists and is already covered by
lanes**. A GPU shader would reimplement twelve effects, four curves, three colour
wheels and a lookup table in WGSL, and every one of them could drift from the CPU
version in a way only an export would reveal. Same cost, more code, a new
divergence surface: the CPU shape wins.

Lesson, recorded because this is not the first time a lane printed a debug number:
**a performance lane must state the profile it ran in, and a decision that turns on
a millisecond must be re-taken in `--release`.** The lane in
`crates/or_render/tests/adjustment_cost.rs` now prints its own profile.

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

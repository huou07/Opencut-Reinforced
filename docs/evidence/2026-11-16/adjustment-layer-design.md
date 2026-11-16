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

1. Measure the two candidate shapes on M5 with a 4-layer stack: (a) GPU
   intermediate + graded backdrop, (b) readback → grade → upload. Record both in
   `docs/reference/quality.md` before choosing.
2. Add `VisualSettings.adjustment: bool` with `skip_serializing_if`, so an older
   project reserialises byte-identically.
3. Add the parity lane: an adjustment layer over a known two-tone backdrop must
   change exactly the pixels its mask covers, in **both** output layouts.
4. Prove it can fail — an adjustment layer that grades only itself leaves the
   backdrop untouched, which is the current behaviour and must fail the lane.

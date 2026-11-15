# 0016 — Compositing primitives belong on the layer, not in the effect stack

Status: Accepted and implemented (2026-11-15)
Supersedes: nothing. Related: [0002](0002-wgpu-render-spine-and-native-interop.md),
[0015](0015-export-frame-handoff-and-hardware-colour.md).

## Context

A clip could be positioned, cropped, faded and given four colour effects. It could
not be multiplied over the picture beneath it, cut to a shape, or key a green
screen. The mission lists these as foundational — "many layers, PiP, alpha, blend
modes, masks, chroma key" — and the capability matrix classified all of them
MISSING.

The obvious implementation is more `EffectReference` variants. It has three
problems:

1. **A blend is not a colour transform.** Every effect in the stack rewrites the
   layer's own pixels and knows nothing about what is under it. A multiply needs
   the backdrop, which the effect pipeline (`process_visual_rgba`, a CPU pass over
   one buffer) does not have.
2. **A mask is geometry, not colour.** It has to scale and rotate with the layer,
   and it has to survive being cropped and moved. Expressing it as a colour effect
   would mean recomputing a shape per pixel in the same pass that grades colour.
3. **A key is a matte.** It decides *where a pixel exists*, which must happen
   before compositing, while spill suppression decides *what colour a surviving
   pixel is*, which must happen after the matte. One effect entry cannot be both.

There was also a hard constraint: `EffectReference` is `Copy` and 149 call sites
depend on it. Changing it is a wide, risky edit for a feature that is not an
effect.

## Decision

Blend mode, mask and chroma key are **layer properties**, carried in
`VisualSettings` beside `transform`, `crop` and `opacity`, and evaluated by the
compositor:

- `VisualSettings::blend: BlendMode` — ten typed modes, drawn by a second
  fragment path (`BLEND_LAYER_SHADER`) that reads the accumulated target as a
  backdrop after a full-frame copy. An all-`Normal` stack pays nothing and never
  enters that path.
- `VisualSettings::mask: Option<Mask>` — rectangle or ellipse, in **the layer's own
  space** (basis points of its own width and height), with feather, rotation and
  inversion. Because it is the layer's geometry, it follows the picture through
  every transform instead of staying pinned to the canvas.
- `VisualSettings::chroma_key: Option<ChromaKey>` — a matte computed in **chroma**
  (BT.601 CbCr), not RGB, so a dim and a bright green produce the same matte, plus
  a spill suppression that desaturates only pixels whose chroma leans toward the
  key.

All three refuse the direct decode-to-NV12 shortcut in `clip_covers_output`, and
each has a test that pins that refusal.

## Consequences

- **Measured cost** (`crates/or_render/tests/compose_stage_cost.rs`, M5/Metal,
  1920×1080, one video plus one text layer, median of 20): keyed +0.10 ms,
  masked +0.39 ms, blended **+1.66 ms**. The blend is the only row paying a
  full-frame copy, and that cost is exact, not incidental: wgpu has no framebuffer
  fetch and no in-pass texture barrier, so a pass that needs to read what it has
  written must end and copy. Recorded in `docs/reference/quality.md`.
- The layer uniform grew from 64 to 128 bytes. Two slots remain free, so the next
  primitive that is a layer property does not need a layout change.
- A blended layer decodes to RGBA rather than NV12, because the NV12 shader has no
  backdrop binding. This was a **defect found by measurement** (`--blend multiply`
  changed a 128-step ramp by 4 steps instead of 48) and is now enforced in
  `layer_wants_planes`.
- The effect stack stays a list of pure colour transforms, which keeps its
  ordering, bypass and (future) preset semantics simple.

## Alternatives refused

- **`EffectReference` variants for all three.** Rejected for the three structural
  reasons above; a blend would need the backdrop threaded into a CPU pass that has
  no access to it.
- **A single "compositing shader" with every primitive.** Rejected because the
  cost would be paid by every layer: 90 % of layers are `Normal`, unmasked and
  unkeyed, and they draw in one pass today.
- **Applying the mask as a post-process over the finished frame.** Rejected: a
  mask belongs to one layer, and a frame-level mask cannot know which layer's
  pixels it is shaping.
- **CPU chroma key before upload.** Rejected: the key has to run at export
  resolution on every frame, and the effect pipeline is already the slowest part.

## Evidence

`docs/evidence/2026-11-15/blend-modes.md`, `masks.md`, `chroma-key.md`,
`compositing-primitives-round.md`; specs `docs/specs/features/effects-audio/spec.md`
(R3a/R3b/R3d, AC15–AC18), `docs/specs/components/renderer/spec.md` (AC12).

# A backdrop you only copy where it is read

Date: 2026-11-29

Host: `debian` (Intel UHD 770, Vulkan, Mesa 25.0.7).

Increment: the "fuse" half of capability-matrix row 177 (`Render-plan compiler`),
measured on the compositor's own blended-layer path.

## The defect

A render pass cannot sample its own attachment, so a layer that names a blend mode
needs the accumulated picture copied into a scratch target first. The compositor did
that with a full-frame blit, every time — even when the layer covered a corner of the
frame.

That is not a rare case, it is the normal one. A title is a handful of glyphs on a
transparent 1920×1080 canvas, and the bridge already computes its ink rectangle and
sets it as the layer's scissor (`text_scissor` in
`crates/or_app_bridge/src/preview.rs`). So the product was copying 8 MB per blended
title to serve a shader that ran inside a 320×180 box.

## The change

`blit_rect_into(encoder, source, view, size, rect)` copies inside a rectangle with
`LoadOp::Load` (never `Clear` — clearing is a whole-target operation and would write
the background into the pixels the scissor protects). The blended path uses it
whenever the layer has a scissor, and keeps the full-frame copy when it does not.

The argument is exact rather than approximate. The blended shader runs only inside
the layer's scissor (the render pass sets the same rect), and `textureLoad`-reads the
backdrop only at the fragment it covers. The destination is written only there. So a
copy of that region, and no other, produces the same bytes everywhere:

- outside the rect the shader never reads, so stale bytes there are never consulted;
- outside the rect the destination is never written, so stale bytes there are never
  a result.

## Measured

`cargo test --release -p or_render --test compose_stage_cost -- --ignored --nocapture`,
1920×1080, medians on this host:

| Row | before | after |
|---|---|---|
| `one_video_layer` (floor) | 6.34 ms | 6.47 ms |
| `video_plus_cached_text` | 7.67 ms | 7.72 ms |
| `video_plus_blended_text` (no scissor) | 13.12 ms | 13.05 ms |
| `video_plus_scissored_blended_text` (the product's case) | **13.05 ms** | **10.71 ms** |

The row that matters is the last: a blended title with the scissor the bridge sets
went from costing 5.3 ms over its unblended counterpart (7.72 → 13.05) to 3.0 ms
(7.72 → 10.71). The row above it is unchanged, which is the point — a layer with no
scissor genuinely covers the frame and genuinely needs the whole copy.

## Lanes

| Claim | Lane | Proven red by |
|---|---|---|
| a scissored blend draws the same pixels inside its scissor as an unscissored one | `crates/or_render/tests/blend_modes.rs::a_scissored_blended_layer_draws_only_inside_its_scissor` | copying `width - 1` columns → `drew 4 pixels differently inside its scissor` |
| it writes nothing outside the scissor | same lane, second assertion | — |
| the unblended stack is unaffected | the pre-existing `blend_modes.rs` and `adjustment_layer.rs` lanes | — |

## Two lessons this cost

1. **The first version of the lane asserted the wrong claim.** It compared the whole
   frame and failed, because an unscissored blended layer legitimately paints outside
   the rect the scissored one is limited to. The comparison that matters is "inside
   the scissor, identical to the unscissored frame; outside it, still the base layer".
   A lane that asserts the wrong invariant fails on correct code and teaches nothing.
2. **A scissor limits where a layer is drawn, not where it is opaque.** A flat layer
   fills its own canvas, so scissoring it changes which pixels it writes, not which
   pixels it covers.

## What is still NOT claimed

- This is NOT layer fusing in the sense the matrix refuses: nothing merges two
  layers' shaders into one pass. It removes a copy, it does not merge draws. Row 177
  stays **PARTIAL**, and its note says so.
- The blended path still costs one extra pass per blended layer, which is structural:
  a render pass cannot sample its own attachment.

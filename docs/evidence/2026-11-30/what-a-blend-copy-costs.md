# What a blend copy costs

Date: 2026-11-30
Host: Debian 13, Intel UHD 770.

## The sentence, and the number it was missing

Row 234 said *"two LAYERS are still never merged, which remains structural: a render pass cannot
sample its own attachment."* Both halves are true, and neither is an explanation a person can act on:
the first says what does not happen, the second names a rule without saying what the rule costs.

## Measured

`cargo test --release -p or_render --test compose_stage_cost -- --ignored --nocapture`, 1920×1080,
median over the lane's repetitions:

| stack | median ms | delta |
|---|---|---|
| one video layer | 6.571 | — |
| + cached text (normal blend) | 7.627 | **+1.06** |
| + masked text | 10.460 | +3.89 |
| + keyed text | 9.814 | +3.24 |
| + ONE blended text | 12.974 | **+6.40** |
| + a SECOND blended text | 19.479 | **+6.51** |

Two things fall out of that table.

**A normal overlay is nearly free** (+1.06 ms) because every normal layer in a stack is drawn in ONE
shared render pass — that is already the fusion the row is accused of not doing, for the layers where
fusion is possible.

**A blended overlay is not**, and the second one costs the same as the first. Each blended layer:

1. copies the accumulated backdrop aside (scissored when the layer has a scissor, full-frame when it
   does not),
2. draws itself into the accumulation reading that copy.

The copy exists because a render pass cannot sample the attachment it writes to. That is the rule the
row named; the price is 6.4 ms per blended layer at 1080p, and a run of them is linear.

## What would remove it, and why it is not free

Ping-ponging between two targets removes the copy: read A, write B, swap. The obstacle is that the
present shader only writes INSIDE the layer's own quad, and `LoadOp::Load` preserves everything
outside it. Writing into B instead would leave B blank wherever the layer does not reach — so
ping-pong needs the pass to cover the whole frame and the shader to emit the backdrop unchanged
where the layer is absent.

That is a shader change plus a full-screen geometry path, not a rearrange, and it is exactly the
"fuse two layers into one pass" the row is about. It is also why the row is still PARTIAL: the
measurement says what the work is worth, and nobody has done it yet.

## What this did NOT do

No code changed in the compositor. The lane gained one row (`video_plus_two_blended_text`) so the
linearity claim is a measurement rather than an inference from one sample, and the matrix row now
carries the numbers.

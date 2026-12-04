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

## The second measurement, which changed the conclusion

The first version of this page said the COPY is the cost, and that ping-ponging two targets would
remove it. Then I added a 64×64 scissored layer, expecting a nearly-free copy:

| stack | median ms (three runs) |
|---|---|
| one video layer | 6.54 / 6.61 / 6.68 |
| + blended, 64×64 scissor | **10.46 / 10.46 / 10.47** |
| + blended, 320×180 scissor | **10.27 / 10.49 / 10.63** |
| + blended, full frame | **13.36 / 13.41 / 13.51** |

A 64×64 copy and a 320×180 copy cost the SAME, so the copy is not linear in area — but a full-frame
copy costs 3 ms more than either. Read those two facts together and the structure is:

- **one extra render pass per blended layer is ~3.9 ms at 1080p**, whatever the rect (that is the
  gap between 6.6 and 10.4 and it does not move with the scissor);
- **a full-frame copy is another ~3.0 ms**, on top, only when there is no scissor to limit it.

So the scissored path — which is what a title, a lower third or a badge actually is — is already
paying only the pass. Ping-ponging would replace the FULL-FRAME COPY with a FULL-FRAME PASS: a wash
for a layer that covers the frame, and a **loss** for the scissored ones that are the common case,
because they already avoid the copy and would gain a pass.

**A single-run reading of 7.45 ms for the 320×180 case almost sent me the other way.** Three runs
give 10.27–10.63 with no overlap against that number; one sample on this host is not a measurement.
The lane's own `measure` helper already takes a median — what it cannot do is make me take three
runs before believing an outlier.

## What would remove it, and why it is not free

Ping-ponging between two targets removes the copy: read A, write B, swap. The obstacle is that the
present shader only writes INSIDE the layer's own quad, and `LoadOp::Load` preserves everything
outside it. Writing into B instead would leave B blank wherever the layer does not reach — so
ping-pong needs the pass to cover the whole frame and the shader to emit the backdrop unchanged
where the layer is absent.

And the numbers above say that trade is a wash at best for a full-frame layer and a LOSS for a
scissored one. **The copy is not what a blend costs; the extra pass is.** Removing the copy would
remove at most 3 of the 3.9–6.8 ms, and only for the layers that do not already avoid it.

That is the honest answer to the row: the remaining work is not "ping-pong the targets", it is
"draw two blended layers in ONE pass", which needs both layers' bind groups available at once and a
shader that composites them in order — a different design, and the one the row's own title names.

## What this did NOT do

No code changed in the compositor. The lane gained one row (`video_plus_two_blended_text`) so the
linearity claim is a measurement rather than an inference from one sample, and the matrix row now
carries the numbers.

# A clip stack that stays on the host

Date: 2026-11-29

## The last half of the GPU effect path, and why it is the last

Every adjustment boundary in a stack is now drawn on the device: the nine
colour-arithmetic effects, blur, clarity, glow, grain, sharpen and the VHS look, composed
as an ordered plan. What remains is a **clip's own** effect stack — the effects on the clip
layer itself rather than on an adjustment layer above it.

ADR 0021 declined that half on an argument: a decoded frame arrives as HOST pixels, so
grading it on the device means uploading the picture and reading it back, and the measured
round trip was 13.95 ms against a 4.00 ms blur.

An argument in a decision record is not a measurement, and four slices have moved the
neighbourhood effects onto the device since. So this slice measured it.

## Measured

`crates/or_render/tests/clip_stack_cost.rs`, `--release --ignored`, 1920×1080, over a
picture with structure in both axes (flat rows cannot see a parity inversion, flat columns
cannot see a displacement):

```
OR_CLIP_STACK host=10.330ms device=28.433ms roundtrip_floor=14.083ms delta=-18.103ms
```

**The device loses by 18.1 ms.** One blur on a decoded frame:

| | ms |
|---|---|
| the host pass, `process_visual_rgba` | 10.33 |
| the device path, upload → blur → readback | 28.43 |
| the floor: one upload plus one readback, no effect at all | **14.08** |

The floor is the whole answer. **An upload and a readback alone cost 14.08 ms, which is
already more than the entire host pass.** No arrangement of effects on decoded pixels can
pay for the trip, because the trip is the expensive part and it is paid before any effect
is drawn.

The fixture is deliberately the device's BEST case — a single gaussian blur, the effect
with the largest device win (2.42× at a boundary). A stack with a glow, a grain or a VHS
pass would widen the host's number and change nothing about the floor.

## What was done with the answer

Nothing in the renderer changed. The row moved from "PARTIAL, argued" to "PARTIAL,
measured", and the lane is kept as a NUMBER rather than deleted: the next person to
propose moving a clip stack has to beat 18.1 ms, and can run the lane to see the current
answer on their own host rather than trusting this page.

That is the same shape as the fade measurement two slices ago, which found `mul_add` 76 %
SLOWER on a loop that was already auto-vectorised: a recorded negative result is worth more
than a plausible argument, because it stops the argument being had again.

## What this does NOT claim

- **Not that the device is slow.** It is fast, and on a stack that is already a texture it
  wins by 1.38× to 3.10×. The claim is narrower: the round trip is the cost, and a decoded
  frame has to pay it.
- **Not that a clip stack can never move.** A future pipeline that decodes straight into a
  texture, or that keeps a clip's graded result on the device across several frames, would
  pay the trip once instead of once per frame. That is a change to the DECODE path, not to
  the compositor, and it is not attempted here.
- **Not that the number is universal.** It is this host's integrated GPU. The lane prints
  its own figure, so a machine with a discrete card can answer for itself.

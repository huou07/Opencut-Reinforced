# Where the round trip goes

Occurred: 2026-11-30

## The question

Row 213's remaining half is "a clip's own effect stack", and it is refused on one number:
a decoded frame arrives as HOST pixels, so grading it on the device pays an upload plus a
readback whatever is drawn. `clip_stack_cost` measures that floor at **4.88–14.08 ms**
depending on the run, against a host pass of 6.1–10.5 ms.

A floor is an argument for stopping, but it is not a diagnosis. If the floor were the
transfer, one could chase a faster upload; if it were the repack, one could stop copying.

## The measurement

`crates/or_render/tests/clip_stack_cost.rs::the_round_trip_floor_is_split_into_its_two_halves`
times the queued form — `composite_layers_pending` up to the submission, then `resolve()`
afterwards — at 1920×1080:

```text
OR_FLOOR 1920x1080 whole=11.874ms before_wait=1.076ms wait_and_repack=10.804ms
OR_FLOOR 1920x1080 whole=13.375ms before_wait=1.994ms wait_and_repack=11.372ms
```

**1–2 ms of submit and transfer. 11 ms of waiting.** The bytes are not the cost; the wait
for the submission that produced them is.

## What that rules out

**A single-copy repack for tight rows.** `1920 × 4 = 7 680` is already a multiple of the
256-byte copy alignment, so 1080p takes the padded-equals-tight case where the loop copies
`height` slices for nothing. That branch was written — one `extend_from_slice` over the whole
mapped range — and measured: **13.509 ms before, 13.375 ms after**, inside the noise. It was
removed rather than kept for its shape, and the reason is written beside the loop so the next
person does not re-add it.

## What it leaves

The wait is the GPU drawing the frame. So the only lever on a decoded frame's stack is
**having fewer frames to move**, not moving a frame faster — which is a statement about what
the pipeline hands the device, not about the readback, and it is why the row stays PARTIAL
with a number attached rather than being closed by a micro-optimisation.

The honest next step, if this is ever revisited, is not a faster copy: it is asking whether
frames could ARRIVE on the device instead of being uploaded per clip. That question belongs to
the media path, not to this lane.

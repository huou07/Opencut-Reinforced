# A blur that pays for its un-premultiply once

Date: 2026-11-29

Host: `debian` (i5-13500T, Intel UHD 770, 20 threads).

Increment: the clarity effect's closing pass, capability-matrix row 175 (CPU half).

## The shape before

Clarity is "blur, then compare each pixel with the blurred average". A blur has to
work on premultiplied colour, or a transparent neighbour drags an opaque one towards
black. So the pipeline was:

1. premultiply the whole frame;
2. blur horizontally;
3. blur vertically;
4. **un-premultiply the whole frame**;
5. contrast, in row bands, reading the un-premultiplied average.

Step 4 is a full traversal of 8 MB whose only reader is step 5 — and step 5 reads
every pixel of that buffer exactly once, in a band that owns a disjoint slice of it.

## The change

The band divides its own average back out, then does the contrast. Nothing else moved:
the premultiply, both blurs and the contrast arithmetic are the ones that shipped.

The correctness argument is about who owns what. `for_each_row_band` hands each worker
`chunks_mut` of the destination, so the averages form a partition of the buffer: no
row belongs to two bands and the rows add up to the frame. Each pixel's average is
therefore divided exactly once. The failure this argument guards against is silent —
a layout that overlapped would divide twice (a darker average, so the contrast pushes
the wrong way) and one that skipped a row would not divide at all. Neither raises an
error, so a lane has to state the arithmetic rather than the absence of a crash.

## Measured

Both shapes were alternated **inside one process**, on the same partial-alpha 1920×1080
frame, nine times each:

```
PROBE_CLARITY fused median=16.372 min=15.405 two_pass median=16.769 min=16.308
              identical=true differing=0
```

Separation between processes is why this was measured that way: repeated runs of
identical code on this host have disagreed by 4 ms (`clarity_8000` came back as 9.39,
12.50 and 12.87 ms across three runs of the same binary in one session). A one-process
alternating comparison is the only one that isolates a 0.4 ms change.

**The saving is small and that is the honest result.** The un-premultiply cost 2.91 ms
median on its own, but the fused contrast band now does the same division work inside a
pass that was already reading those bytes, so 2.91 ms of work does not become 2.91 ms of
savings. What it becomes is 0.40 ms, because the removed pass's cost was mostly memory
traffic that the contrast pass pays anyway.

## Lanes

| Claim | Lane | Proven red by |
|---|---|---|
| the band divides exactly once, and the answer is the one a single divide implies | `crates/or_render/src/lib.rs::a_fused_un_premultiply_divides_the_average_exactly_once` | dropping the divide: `46 127 bytes a single un-premultiply does not explain` |
| dividing twice is not the same frame | same lane | `un_premultiply_in_place` called twice: `34 126 bytes` |
| every band split draws the same frame | same lane, second half | — |

The reference in the first lane is a hand-written contrast loop fed the divided bytes,
so the band cannot agree with its own defect. A lane that called `clarity_band` twice
with different arguments would have proved nothing — which is exactly what the first
two drafts of this lane did, and both stayed green under sabotage. That is recorded
here rather than deleted because it is the useful part: **a lane that reuses the code
under test can only prove the code is consistent with itself.**

## What is NOT claimed

- This does not make clarity cheap. It is still 16 ms at 1080p, dominated by the two
  blur passes.
- Nothing on the GPU changed. Row 175's remaining half (neighbourhood effects on the
  device) still needs the picture to already be a texture, which is ADR 0021's
  argument and has not moved.

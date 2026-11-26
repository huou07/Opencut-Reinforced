# A readback that does not wait

A delivery that encodes packed RGBA — every FFV1 and VP9 export — used to block
the render thread inside `device.poll` for the length of the GPU's copy of the
frame it had just submitted. This page records what that wait cost, what replaced
it, and the four mutants that were planted to find out whether the replacement is
right for the reasons claimed.

## The measurement

`OR_EXPORT_TRACE=1` on a 120-frame FFV1 export of a 1080p composite, Debian 13,
13th Gen Intel Core i5-13500T, Intel UHD 770 through Mesa 25.0.7, release build:

```
compose_median_ms=11.705  render_median_ms=14.476  wait_median_ms=0.584  frame_median_ms=13.328
```

0.584 ms looks small because the median hides the case that matters: `wait_p95` is
8.3 ms and `wait_max` 133 ms. `OR_RENDER_TRACE=1` on a single frame attributed it
directly, with the same adapter:

```
rb_copy_submit 2.37   rb_gpu_wait 7.86   rb_repack 0.74   composite 12.23   render 15.71
```

so the blocking part of a 15.7 ms render is 7.9 ms of pure wait. The NV12 path has
not paid it since the pending-conversion round — `composite_layers_nv12_pending`
submits and returns, and the writer resolves the frame a frame later, which is
why a lane that interleaves CPU work with a queued NV12 readback measures 1.80x
faster than the waited form. The packed path never got the same treatment.

## What shipped

`RenderDevice::composite_layers_pending` plus `PendingRgbaPixels` in
`crates/or_render/src/lib.rs`, the packed sibling of
`composite_layers_nv12_pending` / `PendingNv12Planes`, with the same contract: the
call queues the copy, returns immediately, and `resolve()` waits for exactly this
frame's submission (not every submission behind it) before repacking.

Three decisions inside it are load-bearing:

- **`readback_texture` is now the queued form resolved immediately.** There is one
  implementation of copying and repacking a packed frame, so the waiting path
  cannot drift from the queued one.
- **The staging buffer is pooled per size** (`RgbaReadbackPool`), because a 1080p
  frame is 8.3 MB and a delivery would otherwise allocate and drop one per frame.
  Pooling is also what makes the abandoned-frame case dangerous: when every frame
  allocated its own buffer, an abandoned frame could only leak its own memory.
- **`Drop` waits for the frame's own submission, drains the mapping and unmaps**
  before the buffer goes back to the pool. A cancelled export drops the frame the
  writer had already taken, so this path is not hypothetical.

The export asks for it through a new `RenderOutput::PackedQueued` variant, chosen
in `export_program` for every profile whose writer does not take NV12; the PNG
sequence keeps the waiting variant, because it resolves and writes each frame on
the same thread and has no next frame to overlap with.

## The four mutants

| mutant | result |
|---|---|
| copy from origin `y: 1` instead of `y: 0` | the lane failed, but at `wgpu_core.rs:2239` — the backend refused the copy, so the lane caught it as a validation error rather than as a wrong picture |
| repack with the tight stride (`row_bytes`) instead of the padded one | **at 1920x1080 this SURVIVED** (7680 bytes is already aligned to 256), and only failed once the lane also covered 318x180, whose 1272-byte rows pad to 1280 |
| `Drop` skips the drain-and-unmap | **SURVIVED before pooling** (each frame owned its buffer), **failed after pooling** with a `wgpu error: Validation Error` — which is why the pool and the drop path had to be written together |
| pool not keyed by size | the equality lane failed |

The second row is the one worth keeping: it says a lane for a copy routine must
include a size whose stride is not already aligned, or it is testing the copy on
the one geometry where the mistake is invisible.

## What it bought

Real exports through `or session serve` + `or export start`, 1280x720 project,
144 frames, every frame's `framemd5` identical between the old and new writers
over all 288 stream entries:

```
compose_median_ms  6.352 -> 6.288     (the work moved off the render thread)
render_median_ms  16.653 -> 15.864
frame_median_ms   16.542 -> 15.823
```

and the staged 1080p benchmark, three interleaved runs per profile:

| profile | waited | queued |
|---|---|---|
| FFV1 (`mkv`) | 60.3 / 62.2 / 60.9 / 58.5 / 60.9 / 58.0 fps | 79.6 / 71.9 / 68.6 / 79.6 fps |
| VP9 (`webm`) | 26.8 / 26.8 fps | 28.8 / 29.4 fps |

The VP9 gain is small because libvpx's encode dominates that profile; the FFV1
gain is the readback overlap showing up almost whole.

## What this does NOT establish

- It is not the end of the wait, only of the wait *on the render thread*. A
  delivery is still bounded by its encoder, and the VP9 rows above say so.
- The numbers are one host with an integrated GPU. A discrete card's copy is
  faster and its wait proportionally smaller, so a larger win is not claimed.
- The 1080p benchmark rows move by several fps between runs on this machine; the
  measured statement is the direction and the range, not a single figure.

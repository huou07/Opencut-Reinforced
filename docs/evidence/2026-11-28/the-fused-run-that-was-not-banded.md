# The fused run saved traffic and no time

Date: 2026-11-28
Host: Debian, i5-13500T, Intel UHD 770 (Vulkan, Mesa 25.0.7)
Crate: `or_render`

## How it was found

Reading the pipeline for an unrelated reason, the fused pointwise run stood out as
the only per-pixel pass in the file with no `band` or `for_each_row_band` in it.
One probe settled whether that mattered — the same entry point, at 1920×1080,
medians of nine:

```
FUSE none             median_ms=2.615
FUSE brightness       median_ms=15.349
FUSE five_pointwise   median_ms=61.105
FUSE pointwise_plus_blur median_ms=49.253
```

One pointwise effect costs 12.7 ms above the floor. Five cost 58.5 — five times,
not one. The fusion was working as designed (one read, one write for the whole
run) and buying nothing, because the run itself was a single thread.

## The asymmetry that made the shape legible

`apply_pointwise_run` was called only when the run held **more than one** effect;
a lone pointwise effect fell through to `pointwise_pass` over the whole frame. That
is why `brightness` alone measured 15.35 ms while the fused five measured 61.11:
two call sites, one of them serial, and the serial one was the common case (a
single grade on a clip).

Routing the lone case through the same run is not only a speed fix — it removes the
second implementation of "draw a pointwise grade", which is the shape that has
produced three of this project's lane-clears-a-copy defects.

## What shipped

`crates/or_render/src/lib.rs`:

- `apply_pointwise_run(output, width, run)` now splits the frame into row bands with
  `band_override(blur_band_count(width, rows, true))` and runs the whole effect run
  on each band, keeping the 256-pixel tile walk inside the band for cache locality.
  The serial loop is kept for the one-band case, so a small frame is unchanged.
- The single-effect call site became `apply_pointwise_run(&mut output, width, &[effect])`.

Measured through the same probe afterwards:

```
FUSE none             median_ms=2.484
FUSE brightness       median_ms=4.997    (was 14.535)
FUSE five_pointwise   median_ms=12.547   (was 61.105)
```

And through the compose-stage lane (`crates/or_render/tests/compose_stage_cost.rs`,
`--ignored`, release, real GPU compositor):

```
COMPOSE_COST effect_brightness  median_ms=5.223   (was 13.611)
COMPOSE_COST effect_all_four    median_ms=24.269  (was 55.626)
```

## The lane

`a_banded_pointwise_run_draws_the_frame_the_serial_run_drew` drives the SHIPPED
`process_visual_rgba` at 1, 2, 3, 5 and 8 bands for **both** stacks — one effect and
five — and pins the FNV-1a hash the serial pipeline produced for each before the
change, captured from the pre-change build:

```
PW_GOLDEN one  hash=0x1D3628C131DCF482
PW_GOLDEN five hash=0x341C3AE534E2689D
```

Two hashes rather than one because the two stacks take different code paths, and a
change to either path is invisible to the other's hash. That is the same lesson as
the glow and VHS lanes of the round before this one, applied to an internal branch
instead of to a band boundary.

| mutant | result |
|---|---|
| a band drops the last effect of the run | RED, `2 bands must draw the same frame` |
| brightness scaled by `255.0 / 950.0` (5 %) | RED, `1 effect(s) must draw the frame the serial pipeline drew` |
| brightness scaled by `255.0 / 1_001.0` (0.1 %) | **SURVIVED** — 8-bit output quantises it away |

The surviving 0.1 % mutant is recorded rather than hidden: a hash over 8-bit output
is an exact oracle for changes that move a code value, and a 0.1 % change to a
brightness offset of 0.2 milli-stops does not.

## Clippy found a real seam problem

The band closure initially carried `let run = run;` to move the borrow into the
spawned closure. Clippy rejected it as `redundant redefinition of a binding`, and it
was right: `run` is a shared reference and is `Copy`, so the closure captures it
without the dance. The rebinding was a habit from owning values, not a requirement.

## What this does NOT establish

- Not a GPU path, and not SIMD: the arithmetic inside each pixel is unchanged, which
  is why the hashes match.
- The band count reuses the blur's measured cap of 16. Nobody has measured whether a
  fused grade run wants a different number; it is cheap arithmetic over the same
  bandwidth, so 16 is a plausible reuse and not a measurement of its own.
- The compose-stage numbers move with host load by a few ms (the same row has been
  seen at 3.7 and 5.2 ms). The claim here is the ratio between one traversal and
  five, which is what the fused run is for.
- `POINTWISE_TILE_PIXELS = 256` is still chosen for cache and not tuned; the tiling
  is now nested inside a band, and nobody has measured whether a tile that spans a
  band boundary would be better.

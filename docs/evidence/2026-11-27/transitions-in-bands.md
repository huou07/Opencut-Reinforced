# Transitions in bands

Occurred: 2026-11-27. Host: Debian, `x86_64`, 20 cores, Intel UHD 770 (Vulkan). All
timings are release builds of `crates/or_render`, measured from interleaved binaries on
the same host.

## The shape this round found

The renderer bands the blur (`blur_band_count`), the premultiply pass that wraps it
(`for_each_row_band`), the scope walk (`scope_band_count`) and the compositor's
segments. Transitions were the one frame-wide pass still walking rows in a single
thread — and a transition reads only its own rows and writes only its own pixels, so the
rows are independent by construction.

Five of the nine kinds were expensive for exactly that reason:

| kind | one thread | what it does per pixel |
|---|---|---|
| whip pan | 41.70 ms | eight weighted samples along the trail |
| radial wipe | 20.08 ms | one `atan2` |
| light leak | ~17 ms | two square roots, a colour mix |
| morph | ~9.8 ms | a scaled source coordinate |
| glitch | 5.77 ms | a row displacement |

At 1920×1080 that is 25–42 ms of a frame period spent on rows that never talk to each
other.

## What shipped

`for_each_transition_band(frame, width, pass)` splits the frame into disjoint row bands
and runs `pass` once per band on its own thread, handing each band its own slice and the
index of its first row — so a pass that displaces or smears can still index the ORIGINAL
frame absolutely while writing locally. Six kinds use it: whip pan, radial wipe, glitch,
morph, light leak, film burn.

The band count:

```rust
const MIN_BANDED_PIXELS: usize = 262_144;
const MAX_TRANSITION_WORKERS: usize = 16;
```

Sixteen is measured, not inherited from the core count:

| bands | whip pan 1920×1080 |
|---|---|
| 8 | 9.82 ms |
| 12 | 7.78 ms |
| **16** | **6.30 ms** |
| 20 | 6.62 ms |
| 24 | 6.79 ms |

Past sixteen the bands contend for the rows their neighbours read — a whip pan sample
reaches sideways within its own row, but the cache lines it pulls in are the row's, and
those rows are somebody else's band. The same saturation the blur passes landed on, for
the same reason.

## Numbers

Same binary, medians of nine, floor taken from the same entry point at progress 0:

| kind | one thread | sixteen bands | |
|---|---|---|---|
| whip pan | 41.70 ms | **6.30 ms** | 6.6× |
| radial wipe | 20.08 ms | **3.96 ms** | 5.1× |
| glitch | 5.77 ms | **1.31 ms** | 4.4× |

Measured end to end through `transition_preview_from` at 1920×1080, total cost including
the frame copy (floor 4.5 ms): whip pan 6.94 ms, light leak 7.06 ms, radial wipe 6.08 ms,
morph 4.82 ms, glitch 2.50 ms, film burn 1.34 ms. Every kind is now inside a 60 fps
frame budget at 1080p, which none of the three expensive ones was before.

## What the expression inside a band may NOT change

The radial wipe kept its `atan2`. A sector test with a precomputed sine and cosine is
exact in principle and would have taken it from 19.23 ms to 1.29 ms in one thread, and it
was measured, and it was thrown away:

| comparison | mismatching pixel-directions |
|---|---|
| 321×181, 513 progress values | 11 604 |
| 1920×1080, 513 progress values | 2 738 |

They disagree where the ray passes exactly through a pixel centre, where `atan2` returns
an angle a hair to one side of the threshold. A handful of pixels per frame revealed or
hidden — a different picture produced by a change whose only purpose was to make it
faster. "Nearly the same" is not a category this renderer has.

Banding changes only WHICH THREAD runs a row, so it is the one optimisation in this
round that cannot alter a pixel. That is why it is allowed where the sector test was
not.

## The lane

`a_banded_transition_is_the_serial_transition` compares the shipped renderer — which
picks its band count from the machine — against the same renderer with the band count
forced to one, over all six banded kinds, at 2 500 / 5 000 / 7 500 basis points, on an
853×541 frame:

- above `MIN_BANDED_PIXELS`, so the split is real and the assertion is not measuring the
  serial path twice;
- a height no band count divides evenly, so an off-by-one in the row split shows up.

**Proven red six times**, once per kind: dropping the last row of each band in any single
arm reports that kind by name —

```
assertion `left == right` failed: wipe_radial at 2500 basis points drew a different frame banded than serial
```

with `glitch`, `morph`, `light_leak`, `film_burn` and `whip_pan` each producing their own
line when mutated in turn.

The band count is forced through a `static` that only exists under `cfg(test)`; production
code cannot set it, which is the smallest honest way to give a lane the serial form
without shipping a test switch in the renderer's public signature.

## What this does NOT establish

- **Not a GPU path.** These are CPU threads over pixels in memory. The matrix's GPU
  effect row stays MISSING.
- **Not real-time at 4K.** The same six kinds at 3840×2160 are two to three times the
  1080p cost; the band cap is a fixed sixteen, so a 4K frame gets the same thread count
  over four times the rows.
- **No SIMD.** The inner loops are scalar; nothing in this tree uses `core::arch`, and
  introducing it is a dependency decision this increment did not make.
- **The compositor was already banded**, so a transition drawn over a composited frame
  gains nothing on the composite half — only on the transition half.

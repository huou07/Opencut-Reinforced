# A blur that does not divide

A gaussian blur, a clarity pass and a sharpen all run the same two separable
running-sum passes in `crates/or_render/src/lib.rs`, and every output pixel of
each pass divides four channel sums by that pixel's window width. This page
records what that division costs, what replaced it, and how the replacement was
proven to change no picture.

## The measurement that named the cost

A gaussian blur of radius 8 at 1920x1080 in `blur_cost` on this host (Debian 13,
13th Gen Intel Core i5-13500T, Intel UHD 770 through Mesa 25.0.7, release build):

```
BLUR_COST gaussian_8000 median_ms=12.288 min_ms=10.953
BLUR_COST clarity_8000  median_ms=17.916 min_ms=16.828
```

A throwaway prototype that split each pass into its two halves put the cost in the
write half rather than the read half, at 1920x1080 radius 8:

```
cols_read_only   median_ms=4.180
cols_write_only  median_ms=10.898
```

and the same prototype with the division replaced by a reciprocal multiply plus a
correction:

```
write_div    median_ms=10.918
write_magic  median_ms=7.724   (per-column magic numbers)
write_hoisted median_ms=6.461  (one magic for the interior)
```

The divisor is genuinely a runtime value: a horizontal line's interior has one
constant width but both ramps do not, and the vertical pass carries one width PER
COLUMN because the window clips differently at the top and bottom of each column.
A magic number per interior width is therefore not enough on its own — the ramps
and the vertical pass need a table.

## What shipped

`ExactDivision { divisor: u32, reciprocal: u64 }` in `crates/or_render/src/lib.rs`.
The reciprocal is `ceil(2^32 / divisor)`, so `(value * reciprocal) >> 32` is never
below the true quotient, and two conditionals move it by at most one step in either
direction. It is exact, not a magic-number approximation, which matters because a
blur one rounding step away from the division it replaced is a picture that changed
for no reason. `divisor = 1` needs a reciprocal of exactly `2^32`, which is why the
field is 64 bits.

Three callers use it:

- `write_average`, through a table built once per pass (`exact_divisions`), because
  a pass sees every window width from 1 to `2 * radius + 1`. The interior width is
  hoisted out of the loop, so the hottest stretch of a line still does no lookup.
- `un_premultiply_in_place`, through a `const` table of 256 entries indexed by
  alpha. This is the half of a blur's cost that only appears when the frame has
  transparency in it: an opaque export skips the loop entirely, which is why only a
  matte lane could have caught a wrong reciprocal here.
- `premultiply_in_place` keeps its `+ 127` rounding and its constant divisor of
  255, which the compiler already turns into a multiply.

## Proof that no picture moved

Two lanes in `crates/or_render/src/lib.rs::tests`, and four planted mutants of which
all four went red:

- `the_reciprocal_division_is_the_division_it_replaced` compares against `/` for
  every divisor 1..=257 and every numerator a window sum can produce, then for
  20 000 random 32-bit numerators over nine divisors.
- `a_blur_of_a_partly_transparent_frame_is_unchanged` blurs a 64x48 frame whose
  alpha is 1..=254 and compares it byte for byte with `reference_blur`.

| mutant | result |
|---|---|
| delete the downward correction | the exactness lane panicked |
| shift the product 31 places instead of 32 | six lanes failed |
| use the interior divisor at the ramps | `the_stretched_blur_matches_a_direct_sum_at_every_boundary` and `the_sliding_window_blur_equals_a_direct_sum_over_the_same_window` failed |
| build the alpha table from `alpha + 1` | four lanes failed, including the matte one |

The delivered file is unchanged too: a 144-frame 1280x720 FFV1 export of a blurred
clip was written before and after the change and every frame's `framemd5` is
identical over all 288 stream entries.

## What it bought

The lane that isolates the arithmetic is the one with no banding, because at
1920x1080 both passes are already spread over up to eight threads and are bound by
memory traffic rather than by the divide. A 400x400 frame stays on one band, and
there the change is the arithmetic alone (median of eight runs, release build):

| row | before | after |
|---|---|---|
| `small_400_gaussian_8000` | 1.836 ms | 1.581 ms |
| `small_400_clarity_8000` | 4.127 ms | 4.076 ms |

At 1920x1080 the same change still moves the median of medians, but less, and the
spread on this host is large enough that the honest statement is a range rather
than a figure (eight runs each, interleaved):

| row | before | after |
|---|---|---|
| `gaussian_8000` | 14.896 ms | 12.826 ms |
| `clarity_8000` | 21.215 ms | 20.526 ms |
| `gaussian_20000` | 14.844 ms | 13.432 ms |
| `clarity_20000` | 23.019 ms | 22.724 ms |

A delivered export shows the same direction and the same modest size: three
144-frame FFV1 exports of the blurred project measured `compose` 6.451 / 6.307 /
6.301 ms per frame before and 6.235 / 6.226 / 6.387 after.

## What this does NOT establish

- It is not a GPU effect path. A CPU effect remains a CPU effect; this moved one
  line of it. `nv12_from_pixels` at 1080p still measures 7.2 ms for a full round
  trip, which is what a per-frame GPU effect would pay on this host.
- The banded 1080p rows are memory-bound on this machine, so they do not scale with
  the ALU saving. A host with slower memory relative to its cores would show a
  larger win, and this page does not claim a number for one.
- No product-level promise is made about clarity: its row barely moved at 1080p,
  because two of its three passes are blurs and the third is the local-contrast
  loop that was already banded.

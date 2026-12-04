# A blur cap measured, not chosen

Date: 2026-11-26
Host: Debian 13, Intel i5-13500T (20 logical cores), Intel UHD 770, Rust
workspace at `dc716943` + this increment.

## What was wrong

`blur_band_count` in `crates/or_render/src/lib.rs` splits a frame-wide blur into
`cores.clamp(1, MAX_BLUR_WORKERS)` bands, and `MAX_BLUR_WORKERS` was **8**. The
value came in with the banding round (`6930e004`) and was never measured: the
commit message describes a cap "below the core count so an export that already
rasters one worker per core is not oversubscribed", which is a reasonable guess
and is not the same as a measurement.

Eight is right for an 8-core laptop. On a 20-core machine it leaves more than
half the cores idle for the largest per-frame effect the renderer has.

## How it was measured

`crates/or_render/tests/blur_cost.rs` (`--ignored`) at 1920×1080, with binaries
built at four caps and **interleaved**: the same binary set run in round-robin,
medians compared, because a single before/after pair on this host proves nothing
(the same row varies 8.5–16.3 ms between runs under load).

```
cap   gaussian_8000 (median)   clarity_8000 (median)
  8        12.80 ms                22.11 ms
 12         8.78 ms                13.95 ms
 16         8.78 ms                14.06 ms
 20         9.40 ms                14.83 ms
```

Twelve and sixteen are equal-best; eight is 1.46× slower on the gaussian and
1.57× slower on clarity; twenty is **worse** than sixteen, which is the useful
part of the result: past sixteen the passes contend for memory bandwidth and the
extra threads cost more than they fetch. That is why this is a saturation
measurement rather than "use all the cores".

The cap is now **16**, with the four-cap table in the code comment so the next
person can see it was measured.

## Delivered-file check

`or export start --profile ffv1` on a 1080p project whose only clip carries
`gaussian_blur radius_milli 8000`, 144 frames, three interleaved runs per cap:

| cap | wall clock (s) | file size |
|---|---|---|
| 8 | 2.518 / 2.520 / 2.519 | 31 727 284 B |
| 16 | 2.519 / 2.518 / 2.521 | 31 727 284 B |

Identical — and that is the honest result, not a disappointment: this export is
encoder-bound, `frame_median_ms` 14.5 with `encode_median_ms` 10.0. What moved is
the render inside it (`render_median_ms` 6.05 → 5.08 in one pair, 5.92 → 5.24 in
another), which is 4 % of a frame this encoder dominates. The blur cost only
becomes the frame when the effect is expensive relative to the codec, and a
FFV1 1080p export of one blurred clip is not that case.

## The lane that lets the cap drift

`a_small_frame_blurs_on_one_band` asserted `cores.clamp(1, 8)` — a literal that
had to be edited by hand whenever the cap moved, and that would have said
nothing if it were not edited. It now asserts against `16` and fails when the
cap changes without it, which is the point.

`a_banded_blur_pass_is_the_same_picture_as_a_single_band` iterated `2..=8`.
With the cap at 16 that lane stopped covering the counts the passes can actually
choose, so a boundary error at nine through sixteen would have shipped unseen.
It now iterates to the cap.

## What this does NOT establish

- The measurement is one host with one memory subsystem. A 32-core server may
  saturate somewhere else, and the cap is a constant rather than a per-host
  measurement; making it adaptive per host would need the measurement to run at
  startup, which is a different design and not claimed here.
- The gaussian row and the clarity row do not move by the same factor, because
  clarity does a second pass over the frame besides the blur.
- It is not a GPU effect path: all of this is CPU, and the row for that remains
  MISSING.
- Smaller frames are unaffected: below `MIN_BANDED_PIXELS` the pass stays inline
  and `small_400_gaussian_8000` measured 1.58 / 1.61 across the caps, i.e. noise.

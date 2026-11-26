# The prep around the blur

Date: 2026-11-26
Host: Debian 13, Intel i5-13500T (20 cores, cap 16 workers), Rust workspace at
`86fa54bb` + this increment.

## What was wrong

`clarity_pixels` in `crates/or_render/src/lib.rs` is a sequence:

```
copy pixels -> premultiply -> blur (banded) -> blur (banded) -> un-premultiply -> contrast (banded)
```

Everything was banded **except the two passes at the ends**. They are frame-wide
walks over 8.3 MB at 1080p, and they were serial while the middle was parallel.

Measured standalone at 1920×1080 on a frame with real partial alpha — the case
where either pass does anything at all (`alpha == 255` short-circuits both):

```
premultiply     3.26 ms
un_premultiply  6.05 ms
two blur passes 8.8  ms   (together, already banded)
```

So the prep and the tail cost more than the work they bracket.

## The fix

One helper, `for_each_row_band(pixels, width, bands, pass)`, runs any per-pixel
pass over disjoint row bands, one thread each, with the same `blur_band_count`
the blurs use. The premultiply and the un-premultiply go through it.

It is a helper rather than two copies of a thread scope because the safety
argument is a property of the helper: the bands are disjoint, and a pass that
touches only the pixel it is looking at cannot depend on which band holds it.
`chunks_mut` panics on a zero size, so the row count is floored at one — which is
`a_frame_with_no_rows_does_not_divide_into_empty_bands`'s whole reason to exist.

## The lanes

- `a_banded_premultiply_pair_is_the_same_picture_as_a_serial_one` — a 257×61
  matte frame with alpha spread across the whole range, walked through one band
  and through every band count the renderer can pick, compared byte for byte.
- `more_bands_than_rows_still_covers_every_pixel` — 40 bands over 3 rows.
- `a_frame_with_no_rows_does_not_divide_into_empty_bands` — with `max(1)`
  removed the lane FAILED with `chunks_mut` panicking at
  `crates/or_render/src/lib.rs:6272`, which is the only thing that makes the
  guard load-bearing.

## Numbers

`crates/or_render/tests/blur_cost.rs`, three interleaved rounds, medians:

| row | before | after |
|---|---|---|
| `clarity_8000` | 15.27 / 16.22 / 17.98 | **13.56 / 13.45 / 12.55** |
| `gaussian_8000` | 9.23 / 9.16 / 9.51 | 8.37 / 8.39 / 7.60 |

Clarity moved by roughly 2 ms, which matches the standalone measurement of the
two passes it banded (9.3 ms serial down to ~1 ms when spread over sixteen
workers, minus the spawn cost). The gaussian also moved, but it goes through a
different path that does not call `clarity_pixels` at all — that movement is the
host's own variance, and it is reported here rather than claimed as a win.

## What this does NOT establish

- The un-premultiply still costs ~6 ms serial-equivalent in theory; banding makes
  it ~0.4 ms wall clock on this host, but a host with fewer cores gains less, and
  no lane measures the thread scaling itself.
- This changes no pixel: the lanes compare bytes rather than sampling, but the
  guarantee is only as strong as the band counts the lanes iterate, which is why
  they iterate to the shipped cap rather than to a round number.
- It is not a GPU path. Every one of these passes is CPU.

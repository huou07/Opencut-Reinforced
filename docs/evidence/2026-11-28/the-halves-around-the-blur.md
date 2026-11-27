# The halves around the blur were the expensive part

Date: 2026-11-28
Host: Debian, i5-13500T, Intel UHD 770 (Vulkan, Mesa 25.0.7)
Crate: `or_render`

## The measurement that chose the work

The previous round's survey left two effects far above their neighbours at
1920×1080, medians of nine, floor 1.27 ms:

```
SERIAL glow median_ms=38.628
SERIAL vhs  median_ms=15.702
```

A glow is four passes: isolate the bright part into a scratch buffer, spread it
with the two box passes a gaussian blur also runs, then add it back. The two blurs
have been banded since the blur round. To find out which half to blame, the
`process_visual_rgba` entry point was measured for a bare blur at the same radius
and for a glow at radius 1 (where the blur is nearly free):

```
GLOW floor_none   median_ms=1.046
GLOW blur_r8      median_ms=8.592
GLOW glow_r8      median_ms=41.111
GLOW glow_r1      median_ms=39.361
```

A glow at radius 1 costs essentially what a glow at radius 8 costs, so the radius
— and therefore the blurs — is not where the time goes. Splitting the two serial
walks from the shipped source into a throwaway probe settled it:

```
THRESHOLD serial=20.941 banded=3.164
COMBINE   serial=12.104 banded=3.082
```

33 of the glow's 41 ms was in the two per-pixel walks wrapping a banded blur.

VHS had a different shape and the same answer: its displacement is horizontal, so
a band only ever reads its own row, but its scanline pattern alternates by row
parity.

```
VHS serial=17.468 banded=3.078
```

## What shipped

`crates/or_render/src/lib.rs`:

- `fn for_each_row_band_pair(destination, source, width, bands, pass)` — the glow's
  passes read one frame and write another at the same pixel, so a band needs both
  halves of the same rows. It splits at identical row boundaries rather than
  casting one slice into two.
- `fn glow_threshold_band(band, source, threshold)` and
  `fn glow_combine_band(band, added, amount)` — the two passes, one band each.
- `fn vhs_pixels` now splits by row and calls `fn vhs_band(output, source, width,
  first_row, chroma, darkening)`, which is told the index of its own first row
  because the parity decides which lines darken.

Measured through the shipped entry point afterwards:

```
AFTER none   median_ms=1.119
AFTER glow   median_ms=17.590   (was 41.11)
AFTER vhs    median_ms=4.482    (was 15.70)
```

The remaining glow cost is the two box blurs (8.59 ms at radius 8) plus what is
left of the two walks; radius 1 costs 12.55 ms, so the walks are now ~11 ms
together rather than 33.

## The lanes, and what the mutants said about them

Two lanes, both driving the SHIPPED function at 1, 2, 3, 5 and 8 bands and both
pinning an FNV-1a hash of the whole frame that the serial pass produced before the
split existed — captured by running the pre-change code, not by recomputing the
expectation beside the new code.

`a_banded_glow_draws_the_frame_the_serial_glow_drew` and
`a_banded_vhs_pass_draws_the_frame_the_serial_pass_drew`.

| mutant | lanes | result |
|---|---|---|
| the second band reads the frame's first rows instead of its own | glow | RED, `2 bands must draw the same frame` |
| the threshold weight multiplied by 0.98 | glow | RED, `radius 2 amount 3000 must draw the frame the serial glow drew` |
| the combine's amount increased by 0.001 (0.1 %) | glow | **SURVIVED** — 8-bit output quantises the change away |
| the VHS band counts its rows from zero | VHS | RED, `2 bands must draw the same frame` |

The surviving mutant is the useful one: a hash over 8-bit output is an exact
oracle only for changes that move a code value. 0.1 % of a spread value does not,
so the mutant that carries the claim is 2 % — and the page says so rather than
implying the hash catches everything.

## What this does NOT establish

- The glow is still 17.59 ms at 1080p. Its two box blurs are now the largest
  single line, and nothing here bounds them further.
- Banding is not free at small sizes: the two new passes take the same threshold
  and cap as the blur (`blur_band_count`), so a preview swatch stays serial. That
  threshold was measured for a blur, never for a glow or a VHS pass.
- The VHS parity argument holds because the pattern is `row % 2`. A pattern that
  depended on a running state down the column would not band this way, and no lane
  would catch that by construction — the lane would have to be written with the
  state in mind.
- Nothing here changes what the effects look like: every hash is identical to the
  pre-change serial answer at the two settings that were pinned.

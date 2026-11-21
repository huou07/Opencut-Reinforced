# A grade nobody touched cost 13 ms a frame

Part K asks for performance measured per workload rather than assumed. Walking the
matrix's `GPU effect path` row (163, "effects are CPU RGBA rewrites") meant measuring
what those rewrites cost before deciding anything about a second backend.

## The measurement

`process_visual_rgba` at 1920x1080, fifteen to twenty rounds, release build, on the
macOS M5:

| stack | ms/frame |
|---|---|
| no effects | 0.15 – 0.21 |
| brightness alone | 2.09 |
| contrast alone | 1.97 |
| saturation alone | 2.03 |
| pixelate alone | 1.44 |
| clarity (20 000 milli radius) | 19.03 |
| gaussian blur (8 px) | 16.48 |
| **eight IDENTITY grades** (every slider untouched) | **13.20 – 13.62** |

That last row is the defect. A brightness of 0, a contrast of 1 000, a saturation of
1 000, an exposure of 0, a temperature of 0, a tint of 0, a vibrance of 0 and a hue
rotation of 0 change no byte of the frame, and the renderer rewrote all 8.3 million
bytes eight times to arrive at the picture it started with.

## Two causes, both real

**1. `changes_the_picture` said a neutral contrast was work.** The predicate answered
`amount_milli != 0` for `Contrast`, `Saturation` and `Vignette` together. Contrast and
saturation are GAINS whose identity is 1.0, stored as 1 000 milli; only vignette is
centred on zero. So a contrast of 1 000 — the value every untouched slider carries —
reported itself as changing the picture. The renderer never asked the predicate at
all, which is why the wrong answer had no consequence until now.

**2. The renderer drew every entry it was handed.** Each arm of the effect match
rewrote the whole buffer whether or not the value was the identity.

Both are now one rule each: the predicate answers per-kind identity, and the renderer
asks it — after validating, because an out-of-range value must be REFUSED rather than
skipped (`an_out_of_range_value_is_refused_even_when_it_would_change_nothing`).

## The fusion attempt, and what it taught

The first fix was to fuse every pointwise effect into one pass over the buffer, with a
`pointwise_pixel` function holding the arithmetic once. It was **slower**: 25.09 ms for
a four-effect stack against 8 ms for the four separate loops it was meant to beat,
because the match that picks the formula ran once per PIXEL instead of once per effect.

The working shape is a tiled run: the match stays outside the loop
(`pointwise_pass`), and the buffer is walked in 256-pixel tiles that fit in cache, so
each effect's tight loop reads memory that is already there. Measured after:

| stack | fused | one pass per effect |
|---|---|---|
| 4 pointwise (brightness, contrast, saturation, exposure) | 7.05 ms | 7.35 ms |
| 6 pointwise (vibrance, hue, temperature, tint, posterize, brightness) | 10.33 ms | 10.75 ms |

4 % saved on a stack whose effects are individually cheap — an honest number, not a
headline. The truth this slice found is that **fusion is not where the time was**; the
identity work was, and removing it took the same stack from 13.62 ms to 0.28 ms.

## What this is not

- No GPU path. Row 163 stays MISSING and this evidence does not claim otherwise: what
  changed is that the CPU path now refuses to do work that cannot change a picture.
- No SIMD. The loops are the same arithmetic with the same `f32` rounding, which is why
  the fused result is byte-identical (`a_fused_run_is_the_same_picture_as_a_pass_for_each`).
- The blur-class effects (clarity 19 ms, gaussian 16.5 ms) were UNCHANGED by this slice
  and were then the largest cost in a realistic stack. A later slice improved them on
  the CPU rather than with a second backend — 9.6 ms and 14.0 ms — by walking each line
  in three stretches and fusing the window slide into the same traversal as the write:
  `docs/evidence/2026-11-22/blur-passes-fused.md`. A second backend is still what a
  neighbourhood effect would need to go below that, but the number it has to beat is now
  9.6 ms, not 16.5.
- `POINTWISE_TILE_PIXELS = 256` was chosen for cache, not tuned per host. A different
  number would move the 4 % by a point or two and not change the shape.

## Lanes

`crates/or_render/tests/pointwise_fusion.rs`:

| lane | what it holds |
|---|---|
| `a_fused_run_is_the_same_picture_as_a_pass_for_each` | 8-effect stack, byte-identical to eight separate calls |
| `a_pointwise_effect_between_two_others_does_not_break_the_run` | a blur splits the run and keeps its place |
| `a_bypassed_effect_is_left_out_of_the_run_as_well_as_the_match` | bypass bit 1 removes the contrast from both paths |
| `transparency_survives_a_fused_run` | alpha unchanged on every pixel |
| `a_neutral_grade_costs_nothing_and_draws_the_same_frame` | the eight identity values are reported as no-ops AND return the input |
| `an_out_of_range_value_is_refused_even_when_it_would_change_nothing` | pixelate 500 stays an error |
| `a_neutral_stack_costs_almost_nothing_to_draw` | a COST guard: below 6× the empty cost |

Proven red: the `! = 0` polarity on contrast/saturation fails the neutral lane
(`a neutral grade must hand back the frame it was given`); removing both identity
skips fails the cost guard at `86 250.0 us against 3983.7 us for no stack`.

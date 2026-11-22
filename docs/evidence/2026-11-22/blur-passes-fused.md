# The blur's second traversal was the cost

`docs/evidence/2026-11-21/effect-stack-cost.md` closed with the neighbourhood effects as
the largest remaining cost in a real stack — clarity 19.03 ms, an 8 px gaussian 16.48 ms
at 1920x1080 on the M5 — and the conclusion "a second backend is what they would need".
That conclusion was not tested; this page tests the cheaper hypothesis first: how much of
those 13 ms is the arithmetic, and how much is how the arithmetic is arranged.

## What the passes actually cost

A new measurement lane, `crates/or_render/tests/blur_cost.rs`, times `process_visual_rgba`
at 1920x1080 in release mode over twenty runs and prints `BLUR_COST`. Before any change:

| stack | ms/frame |
|---|---|
| no effects | 0.184 |
| gaussian blur, 8 000 milli radius | 12.873 |
| gaussian blur, 20 000 milli radius | 12.854 |
| clarity, 8 000 milli radius | 18.041 |
| clarity, 20 000 milli radius | 17.800 |
| allocate and zero one 8.3 MB buffer | 0.042 |
| copy the frame | 0.000 |

Two facts fall out. Allocation is not the cost — 0.04 ms of 13. And the radius barely
matters, 8 px and 20 px are the same price, which is what a running sum buys and what a
kernel would not. So the cost is the two passes themselves, and clarity is gaussian plus a
third traversal, as expected.

The passes, timed on their own through `box_blur_axis` at 1080p radius 8: horizontal
3.99 ms, vertical 7.53 ms, pair 11.50 ms. The vertical pass was nearly twice the
horizontal one for the same number of samples.

## What was tried, and what failed

A throwaway experiment lane (now deleted) compared shapes byte-for-byte against the
shipped one before timing them:

- **Row slices with `chunks_exact`** — 4.03–4.44 ms against 4.02. No change.
- **Four rows per walk**, to give the out-of-order engine more to chew on — 4.07–4.53. No change.
- **Column blocks of 8, 16, 32, 64, 128 rows** — 11.5, 9.36, 8.67, 8.41, 8.97 against 8.14. All
  slower; blocking a sequential walk buys nothing and costs a pass.
- **A magic reciprocal instead of the divide** — 5.77 ms. Exact, and slower: the divide is
  not what the time is going.
- **No divide at all**, to price it — 3.60 ms. So the whole divide is about 1.2 ms of 4.02.

What did help was noticing the window is not the same shape along a line. It grows while
clipping at the left edge, is exactly `2 * radius + 1` wide in the middle, and shrinks
again at the right. One loop therefore carries an edge branch and a variable divisor at
every pixel. Split into three stretches — ramp in, interior, ramp out — the interior has
neither:

| pass | one loop | three stretches |
|---|---|---|
| horizontal | 4.02 | 3.49 |
| vertical | 7.55 | 4.67 |
| pair | 11.52 | 8.30 |

## The part that was not obvious

Porting the vertical stretch into the shipped function gave 6.62 ms, not 4.67. The
difference was not arithmetic — the output was byte-identical, and the experiment's own
function placed in the same binary measured 1.72 ms beside the port's 6.62.

The port had split each stretch into two traversals of the columns: one to write the row,
one to slide the window. The experiment fused them, writing and sliding in the same walk
over the row's columns. Fusing them in the shipped function took the vertical pass from
6.62 to 4.07 ms with no other change:

| vertical pass | ms |
|---|---|
| one loop, edge branch and variable divisor per pixel | 7.53 |
| three stretches, write and slide in separate traversals | 6.62 |
| three stretches, write and slide fused | 4.07 |

The lesson worth recording: on this machine a second pass over a row of 1920 pixels costs
about 2.5 ms at 1080p, which is more than the arithmetic it performs. A "cleaner" split
that reads and writes the same slice twice is a pessimisation.

## The result

`process_visual_rgba`, release, M5, twenty runs, same picture, before and after:

| stack | before | after | change |
|---|---|---|---|
| no effects | 0.184 | 0.165 | — |
| gaussian, 8 000 milli radius | 12.873 | 9.631 | −25.2 % |
| gaussian, 20 000 milli radius | 12.854 | 9.512 | −26.0 % |
| clarity, 8 000 milli radius | 18.041 | 13.968 | −22.6 % |
| clarity, 20 000 milli radius | 17.800 | 14.331 | −19.5 % |

The gain is smaller end to end than in the passes alone (8.09 ms against 11.50 for the pair,
−2.9 ms; the blur only fell 3.2 ms) because the premultiply pair around the passes costs
about 1.2 ms and does not move: measured on an opaque frame, premultiply 0.489 ms and
unpremultiply 0.726 ms.

## Why the rewrite is safe

The old form's whole correctness rested on the clamped window, and the new form changes
which index each position reads at, so the existing lane —
`the_sliding_window_blur_equals_a_direct_sum_over_the_same_window` — is not enough on its
own: it runs at 23x17 and radius 1–5, where radius 12 never exercises a real interior.

`the_stretched_blur_matches_a_direct_sum_at_every_boundary` sweeps radius 1, 2, 3, 7, 12
against widths `2r+1`, `2r+2`, `2r+3` and 40 — the last three straddle the switch to the
short-line path at `width < 2 * radius + 2` — and compares the whole pipeline with a direct
sum over the same window computed from scratch, on a frame with varying alpha.

**Proven red**, twice, while the rewrite was being developed:

1. The first form ran the interior's slide on the last interior position, where the entering
   pixel is the first pixel of the *next* row. The boundary sweep failed at 21x24 with
   `index out of bounds: the len is 112 but the index is 112`.
2. Giving the last interior position its own write and subtract but restoring the entering
   add — the plausible-looking "just make the count 2r+1" fix — again failed the boundary
   sweep, on the read rather than the count.

Both were wrong in the same place: the right edge of the picture is where the window stops
entering, and the last interior position is the one that reaches it.

## What this is not

- No GPU path. The matrix's `GPU effect path` row stays **MISSING**; what changed is the
  CPU arrangement, and the claim that a second backend is what a blur needs is now
  *narrower* than it was, not withdrawn: a gaussian is still the largest line in a
  realistic stack, at 3.9 ms after the banding in
  `docs/evidence/2026-11-22/blur-banded-across-cores.md`.
- No SIMD and no `f32` arithmetic. Every pass is still integer `u32` sums with the same
  rounding, which is why the output stays byte-identical.
- The premultiply pair is untouched. It is 1.2 ms of the remaining 3.9 and would be the next
  thing to look at, not this slice's business. The passes themselves have since been banded
  across cores — see `docs/evidence/2026-11-22/blur-banded-across-cores.md` — which took the
  gaussian from 9.99 to 4.00 ms and clarity from 14.62 to 5.27.
- The numbers are one host. The M5's cache behaviour is why fusing the traversals mattered;
  a host with different line sizes could see a different size of the same win.

## Lanes

| lane | what it holds |
|---|---|
| `crates/or_render/tests/blur_cost.rs::where_a_blur_spends_its_time` | `#[ignore]`d measurement of the stacks above plus the alloc and copy baselines |
| `crates/or_render/src/lib.rs::tests::the_stretched_blur_matches_a_direct_sum_at_every_boundary` | five radii × four widths across the short-line switch, against a direct sum |
| `crates/or_render/src/lib.rs::tests::the_sliding_window_blur_equals_a_direct_sum_over_the_same_window` | the original guard, kept |
| `crates/or_render/src/lib.rs::tests::a_blur_conserves_a_white_glyphs_energy_instead_of_dimming_it` | light conservation over transparent neighbours |
| `crates/or_render/tests/{clarity,glow_and_grain,blur_variants}.rs` | the effects built on the same two passes |

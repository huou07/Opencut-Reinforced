# A glow adds light, a grain repeats itself

Date: 2026-11-17
Revision: `90ce7814` + this round

## Two effects whose value is in what they must *not* do

Both rows were `MISSING | —` in the matrix. What makes them worth their own round
is that neither is a variant of something already there, and each has a failure
mode that looks like success:

- a **glow** is not a blur. A blur redistributes what is there; a glow adds the
  bright part back on top of itself. Get the threshold wrong and every mid-grey
  hazes, which reads as "the picture got softer" rather than as a bug.
- a **grain** is not noise. Noise is random per render; grain must be **the same
  grain** in preview and in export, or the two disagree by construction and a
  golden-frame comparison is meaningless.

## The decisions

**The glow's threshold is a constant, not a control.** It sits halfway from the
frame's own midtone to white (`GLOW_THRESHOLD_BASIS_POINTS = 5_000`). A threshold
control that can be moved down far enough stops being a glow: everything is bright,
the frame hazes, and the one control that caused it is the thing a person cannot
reason about afterwards. The two knobs that do the work are the radius and the
amount.

**The glow is two passes, because one cannot work.** A single pass over the picture
cannot add a blurred copy of itself to itself: the copy has to be complete before
the addition starts. So the bright part is isolated into a scratch, spread with the
same two-pass box the gaussian uses, then added back. Sharing the box is why a
glow's radius means the same thing a blur's does.

**The isolation is premultiplied.** An average over straight-alpha colour pulls
transparent neighbours in, which is the argument the gaussian's own comment already
makes.

**The grain is a hash of the cell, never of the clock.** A cell is
`(row / size, column / size)`, mixed with the two 32-bit constants a position
mixer uses, and every pixel in a cell shares the value — so a coarse grain looks
like film rather than like per-pixel noise. The same frame number gives the same
grain on every machine, which is what makes preview/export parity and golden frames
possible at all.

**Grain moves the channels together.** Film grain is luminance texture, not a tint:
a flat grey must stay grey.

## Lanes

`crates/or_render/tests/glow_and_grain.rs`, seven marks:

| claim | how |
|---|---|
| a glow lights the pixels beside the source and not the corner | a dark frame with one bright square: +8 or more next to it, byte-identical at (2, 2) |
| a frame with nothing bright enough gains nothing | a flat `0x40` frame under a 100 % glow is unchanged — the threshold doing its job |
| a glow never darkens | every pixel of a real frame is compared before and after |
| zero is the identity | radius 0, amount 0, grain 0 — byte for byte |
| **the grain is the same grain every time** | two renders of the same frame are byte-identical, **proven able to fail** by drawing from an atomic counter: `the grain must not change between renders` |
| grain is monochrome | every pixel has `r == g == b` |
| a coarse grain shares its value across a cell | within one 8×8 cell a size-8 grain is one value; a size-1 grain is not |

## The journey, and what it caught in the existing suite

`scripts/ui_scenarios/glow-and-grain.json` (32 steps) fills the four fields, applies,
saves, and asserts five values in the project. **PASS on macOS and Debian**, and
**proven able to fail** by dropping `grain_amount`/`grain_size` from the
modified-effect table: `expected …effects.1.kind to be grain but it is null`.

**Adding four fields broke a different test, for a real reason.** The inspector grew
by two rows, and `timeline selection supports Ctrl+D and zoom stays presentation-only`
used `scrollUntilVisible(..., 200)` to reach the transition dropdown. That step no
longer travelled far enough, and the failure was **not** an assertion — it was a tap
landing on whatever was under the fixed offset. The fix was the helper this file
already has: `_scrollInspectorTo` walks the scroll position until the widget exists
instead of guessing a distance.

That helper was then extended to call `ensureVisible` once the row exists, which
**broke a different assertion in the same test**: `TRANSFORM` was expected on screen
and the extra scroll pushed the heading off it. So the extension was reverted and the
`ensureVisible` moved to the one call site that needed it — a row can be *built* and
still sit under the pinned commit bar, where a tap lands on the bar. Two changes, one
lesson: **a scroll helper that quietly moves further than its caller asked is not a
fix, it is a second behaviour.**

## Wiring

Two new kind codes — `Glow` = 16, `Grain` = 17 — with the four places that have to
agree (core enum, catalogue, bridge tables plus `LAST_EFFECT_KIND`, the shared value
shape). The lane
`every_kind_the_writer_knows_is_appended_by_the_loop` failed twice in this round,
once for each effect:

```
the table has [1, 2, …, 15] but LAST_EFFECT_KIND is 17
```

That is the same lane catching the same omission on the same person, which is what
it is for.

## Gates

| gate | result |
|---|---|
| `cargo test --workspace` (macOS) | **1 266 passed / 0 failed / 35 ignored** |
| `or_render --test glow_and_grain` | 7 passed on macOS and Debian |
| `or_core --lib` | 522 passed |
| `flutter test` | **683 / 683** |
| `flutter analyze --no-pub` | clean |
| `cargo fmt --all -- --check`, `clippy -D warnings` | clean (one `&mut Vec` → `&mut [u8]` from clippy) |
| `scripts/check-repo.sh` | PASS (1 286 tracked files) |
| journey `glow-and-grain` | **PASS macOS, Debian and Windows** (32 steps; the Windows run in the interactive desktop session, `exit=0`) |

## Limits

- **The Windows journey passed** in the interactive session; an earlier SSH attempt
  would have been session 0, which is why `schtasks` is the only route recorded here.
- **No export measurement.** The lanes measure pixels through
  `process_visual_rgba`, which is the function an export calls, but no delivered
  file was decoded for this round. The claim is "these kernels produce these pixels
  through the shared path", not "this file looks like this".
- **The glow's threshold is not adjustable.** That is deliberate and argued above,
  but it does mean a very dark frame can only be made to glow by other effects.
- **Grain has no animation or seed control.** A grain that moves with the frame
  number would need the renderer to know the frame index, which it does not.

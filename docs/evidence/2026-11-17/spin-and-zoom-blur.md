# Two shaped kernels, and the unit bug a journey caught

Date: 2026-11-17
Revision: `ca28451e` + this round

## What was missing and why it is not one feature

The matrix had one row, `Blur variants (directional, radial, zoom) | MISSING`, and
that row was wrong twice over: `motion_blur` already shipped a **directional**
streak a round earlier, and the two remaining variants were listed as if they were
settings on the same thing. They are not. They answer three different questions:

| kernel | what a pixel averages | the one number |
|---|---|---|
| `motion_blur` | along one line through the pixel | distance + **orientation** |
| `spin_blur` | along the pixel's own arc about the frame centre | sweep in milli-degrees |
| `zoom_blur` | along the pixel's own radius toward the centre | reach in basis points |

A spin cannot be a directional streak: the smear direction changes with the angle
from the centre, so no single angle describes the frame. A zoom cannot be a spin: a
radius stays a radius.

## The decisions

**The streak's angle is orientation, not travel.** One frame cannot know which way
the subject was going, so the kernel is centred on the pixel and the angle decides
which line it lies on. The label says "Blur angle", not "direction of motion".

**A half turn bounds the spin.** Past 180° a pixel's arc starts overlapping its own
opposite side, and the whole frame converges toward its average. The bound is a
refusal, not a clamp: the model rejects 180 001 and the CLI does not silently
shorten it.

**A zoom is centred on the pixel too**, reaching `reach/2` inward and the same
outward, for the same reason: a dolly blurs both sides of the plane of focus, not
one side only.

**6 000 basis points is the bound on a zoom's reach.** 10 000 would draw every pixel
all the way to the centre, averaging the whole frame onto a point.

**Premultiplied before averaging, in all three.** The argument is the one the
isotropic blur's comment already makes: an average over straight-alpha colour pulls
every transparent neighbour in, so a blurred white glyph over black comes out grey
rather than white-with-soft-edges.

## The lanes, and the one that caught my own fixture

`crates/or_render/tests/blur_variants.rs`, five marks:

| claim | how |
|---|---|
| a spin keeps the radius and leaves the axis | a point 20 px right of centre, swept 60°: the centroid's distance from the centre stays within 2 px of 20, and the bright pixels spread over ≥ 4 rows |
| a zoom keeps the angle and reaches inward | the centroid stays on the horizontal axis, and the leftmost bright pixel is closer to the centre than the point was |
| the three kernels differ | pairwise `assert_ne!` on the processed frames, including against the gaussian |
| zero is the identity | byte-for-byte, for both signs |
| a symmetric sweep stays symmetric | a point on the vertical axis, swept 40° both ways, must produce a left-right mirror within 2 levels |

**The symmetry lane failed first, and the fixture was wrong, not the kernel.** In a
64-pixel frame the centre falls at 31.5 — between two pixels — so a symmetric sweep
comes out one pixel asymmetric for a reason that has nothing to do with the
rotation maths. Enlarging the fixture to 65 pixels put the centre on a pixel and
the lane passed. The tolerance was not moved.

**The zoom lane was proven able to fail:** forcing the kernel's scale to a constant
made it report `a zoom must reach inward from the point: leftmost bright is 52`.

## The unit bug the journey caught

`scripts/ui_scenarios/spin-zoom-blur.json` fills `Spin blur (°)` with 30 and
`Zoom blur (%)` with 20, applies, saves, and asserts four values in the project.
It failed with:

```
expected …effects.1.value.amount_basis_points to be 2000 but it is 200
```

The zoom amount was parsed by `_percentToMilli`, which multiplies by **10** — the
convention for a milli-scaled percentage where 100 % is 1 000 — while the model
stores **basis points**, where 100 % is 10 000. The panel said "%" and wrote a tenth
of the number. Fixed by using `_basisPercentToBasisPoints` (×100, bounded 0…10 000)
and clamping to the model's own bound; the label now reads through
`_basisPercentLabel`, the same pair the mask geometry uses.

**Proven able to fail:** removing the `spin_blur_sweep` kind from the modified-effect
table makes the journey report
`expected …effects.0.kind to be spin_blur but it is zoom_blur` — the spin never
reaches the project and the zoom slides into slot 0.

## Wiring, and the table that has to agree with itself

Adding a kind means touching four places, and a lane now pins that they agree:

1. `EffectReference` in `crates/or_core/src/timeline.rs` (validation,
   `changes_the_picture`, `wire_name`, `from_wire_values`);
2. the catalogue in `crates/or_core/src/effect_catalog.rs`;
3. `effect_kind_code`, `effect_kind_modified`, `effect_from_view` and
   `LAST_EFFECT_KIND` in `crates/or_app_bridge/src/api/project.rs`;
4. `effect_values` in `crates/or_app_bridge/src/api/effect_library.rs` (the shared
   value shape a saved look and a track stack both use).

`every_kind_the_writer_knows_is_appended_by_the_loop` **failed** the moment
`LAST_EFFECT_KIND` moved to 15 while its own table listed 13 kinds:
`the table has [1, 2, …, 13] but LAST_EFFECT_KIND is 15`. That is the lane doing
its job on the person who wrote it.

## The dead field behind the same edit

`flutter analyze` flagged `_busy` as a field that could be `final`, which is the
lint way of saying it is **never assigned**. It gated the two automation editors, so
they stayed enabled while the panel was saving or loading.

My first reading of that was wrong in an interesting way: I claimed the editors
also stayed live on a **locked** track, and wrote a test for it. The test printed
what was on screen and the answer was that a locked track replaces the whole
inspector body with *"Unlock the selected track to edit clip settings."* — no editor
is built at all. The claim was corrected, the comment now says what is true, and the
test asserts the real behaviour: one sentence, no `AutomationEditor`, no Apply
button.

`_busy` is now a getter over `_saving || _loading || widget.busy`, the same
condition the Apply button has always used, so the two surfaces agree by
construction rather than by coincidence.

## Gates

| gate | result |
|---|---|
| `cargo test --workspace` (macOS) | **1 259 passed / 0 failed / 35 ignored** |
| `or_render --test blur_variants`, Debian | 5 passed |
| journey `spin-zoom-blur`, Debian | **PASS** (29 steps) |
| journey `spin-zoom-blur`, Windows | **PASS** (29 steps, interactive session via `schtasks /run /tn OrSpin`) |
| `or_render --test blur_variants` | 5 passed |
| `or_core --lib` | 522 passed |
| `flutter test` | **683 / 683** |
| `flutter analyze --no-pub` | clean |
| `cargo fmt --all -- --check`, `clippy -D warnings` | clean |
| `scripts/check-repo.sh` | PASS (1 283 tracked files) |

## Limits

- **The journey ran on all three hosts** — macOS, Debian and Windows (the Windows
  run in the interactive desktop session, not over SSH).
- **No export measurement of the two new kernels.** The lanes measure pixels
  through `process_visual_rgba`, which is the same function an export calls, but no
  delivered file was decoded for this round. The directional streak has one from
  the previous round; these two do not.
- **`motion_blur` and `spin_blur` are not composable into a single "shaped blur"
  control.** They are three catalogue entries, which is honest about being three
  kernels but means a person looking for "blur" has to read three labels.

# The five stylize looks — and the two ways a look can be wrong without failing

Date: 2026-11-25
Scope: `crates/or_core/src/timeline.rs`,
`crates/or_render/src/lib.rs`, `crates/or_render/tests/stylize.rs`,
`crates/or_core/src/effect_catalog.rs`,
`crates/or_app_bridge/src/api/{views,project,project_clip_settings}.rs`,
`crates/or_cli/src/commands.rs`,
`apps/or_app/lib/{project,screens,production}/…`

## What was missing

`docs/reference/capability-matrix.md` carried one row for the whole look family:

    | Stylize (glitch, pixelate, edge, sketch, VHS) | PARTIAL | … |
    **Still missing**: glitch, edge detect, sketch, VHS, and any pixelate that
    snaps to a fixed screen grid rather than composition pixels

Pixelate had shipped end to end on 2026-11-22 (average-per-block, alpha averaged
with colour, four renderer lanes, two proven-red mutants). The other four were
absent, and they are absent in a way that matters: the matrix's row is what a
person reads before deciding whether the product does "stylize", and four missing
looks out of five is not a footnote to it.

The four are cheap in a way that makes them worth doing first: each is a pure
function of one frame's pixels, so none of them needs a second frame, a decoder
contract, a new dependency, a licence question or a plugin host. That is the
opposite of the other missing rows (temporal motion blur needs a decoder
contract; Rive and plugin hosts need a runtime).

## A look is a function of the pixel, never of the clock

The obvious glitch implementation reads a random number at draw time, or steps
with the playhead, so the tear appears to crawl. It looks better in a still and
is wrong in a renderer, because the preview and the export would draw DIFFERENT
frames for a project that never changed — and a still export would draw a third.

So the glitch derives each band's displacement from a hash of the BAND INDEX,
which is the same rule `grain_pixels` already followed for film grain:

```rust
let index = (band_start / band) as u32;
let mut value = index.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
value ^= value >> 13;
value = value.wrapping_mul(0xC2B2_AE35);
value ^= value >> 16;
let shift = ((value as f32 / u32::MAX as f32) * 2.0 - 1.0) * distance as f32;
```

Nothing reads the clock, the frame number or a seed, which is what
`a_glitch_draws_the_same_frame_every_time` pins.

The band's sample column is CLAMPED to the frame edge rather than filled with
black. Repeating the last column reads as a tape smear, which is the effect;
black bars would read as a renderer that forgot to fill the frame.

## The arithmetic that is wrong the obvious way: `sqrt(2)`

Edge detection wants "how fast does the picture change here". The obvious
measurement is a pair of axis differences — luminance to the left minus
luminance to the right, and above minus below. It is one subtraction per axis
and it is biased: on a diagonal edge each axis difference is `cos 45°` of the
true gradient, so their sum is `sqrt(2)` times the vertical case.

The lane measures it rather than asserting it from theory. On one fixture with a
vertical edge and a diagonal edge of the same contrast:

| Gradient | vertical | diagonal | ratio |
|---|---|---|---|
| Sobel | 100.0 | 111.8 | **1.12** |
| axis differences | 100.0 | 141.4 | **1.414** |

The lane's bound is `< 1.25`, chosen between the two measurements rather than
guessed. Proven red by replacing the Sobel with axis differences:

    a diagonal edge must not be drawn 1.400 times as hard as a vertical one
    (35 against 25); an axis-difference gradient measures 1.414

The sketch is the same measurement read the other way: `255 - (255 - luma) *
0.22` minus the magnitude, i.e. dark lines on pale paper. A separate edge
function would eventually drift from the sketch's, and then the two looks would
disagree about where the picture's edges are.

## The defect the range check hid for one commit

`band_milli` was first written with `min: 1_000, max: 200_000` and the unit doc
"milli-pixels of the composition". Both halves were wrong and the first was
fatal: the renderer computes the band as a fraction of the PICTURE's height, so a
minimum of 1 000 meant the smallest possible band was the whole frame. A glitch
could never draw more than one band, whatever the caller asked for — a control
with one reachable value.

The range is now `10..=1_000` thousandths of the picture height, and the lane
that catches the regression is aimed at the mechanism directly. Its first
sabotage attempt did NOT go red:

    // attempt 1 — stayed green
    for band_start in (0..height).step_by(height) {

Green, because the band divisor was still `band`, so the stale value kept
producing per-band indices and the row reader still saw different shifts. The
sabotage had not reached the mechanism the lane names. The second attempt
removed the divisor as well:

```rust
for band_start in (0..height).step_by(height) {
    let index = 0_u32;
    let rows = height - band_start;
```

and the lane failed with what it should:

    neighbouring bands must be able to differ, or this is a whole-picture shift
    wearing a band control: [-1, -1, -1, -1]

**The lesson is the one worth carrying:** a lane that stays green under a
sabotage is evidence about the SABOTAGE first and about the lane second. Reading
it the other way rewrites a good lane to chase a change that never landed.

## Three surfaces, and a table that went red on its own

The four kinds travel through six tables, and the temptation is to thread the
ones the compiler complains about and stop. The compiler finds three of them
(`effect_kind_code`'s exhaustive match, the views struct literal in
`frb_generated.rs`, `effect_library`'s two matches). The other three are
hand-maintained lists the type system cannot see:

- `sample_effect_of(kind)` in the bridge's own test module — found by
  `every_kind_the_writer_knows_is_appended_when_a_caller_names_it`, which panics
  `sample_effect_of has no entry for kind 21`;
- the CLI's flag ladder, `apply_effect_flags` plus the neutral check in the
  upsert;
- the app's `effect_kind_naming.dart`, found by
  `effect_kind_naming_test.dart`, which reads `wire_name` out of
  `crates/or_core/src/timeline.rs` by SOURCE TEXT rather than restating it. That
  lane failed three ways the moment the engine learned the four kinds, before
  anybody remembered the app existed:
  `every effect the engine can send has a kind here`,
  `every kind has a name in the stack, not a code`,
  `the two directions agree for every kind, in the engine's order`.

That is the copy-discipline lane from 2026-11-22 (AC30, evidence
`effect-kind-table-last-arm.md`) doing exactly the job it was built for: the
app's list is a copy, and the lane is what stops the copy falling behind.

Two more lanes had to be aimed twice. The CLI lane
`the_stylize_looks_reach_the_file_with_the_numbers_they_were_given` only went red
on the third sabotage, because the first two changed a default that the flag's
own value overrides — `unwrap_or` is never reached when the caller supplied the
number. The working sabotage replaced the read of the clip's existing value with
`None`, and the lane reported `the glitch is still on the clip`.

## Proven red, four times

| Lane | Sabotage | Result |
|---|---|---|
| `a_glitch_displaces_each_band_by_its_own_amount` | shift the whole picture as one band | `[-1, -1, -1, -1]` |
| `an_edge_detector_draws_a_diagonal_almost_as_hard_as_a_vertical` | axis differences for Sobel | `1.400` against a bound of 1.25 |
| `the_stylize_looks_reach_the_file_…` | do not read the clip's existing value | `the glitch is still on the clip` |
| `the four stylize looks reach the clip through the inspector` | band unit `* 10` → `* 1` | `Expected: <125> Actual: <13>` |

The inspector row is the one worth keeping: the panel's band field reads a
PERCENTAGE of the picture height and the model stores thousandths, so 12.5 % must
become 125. Off by one decimal place the look still renders, still looks like a
glitch, and is wrong by 10×.

## Verification

- `cargo test -p or_core --offline --lib effect` → 35 passed (the schema covers
  every value it carries, 24 kinds, and each round-trips through its own slots).
- `cargo test -p or_render --offline --test stylize` → 9 passed.
- `cargo test -p or_core --offline --lib catalog` → 26 passed (every effect the
  renderer draws has an entry, every entry changes the picture at its default).
- `cargo test -p or_app_bridge --offline --lib effect` → 20 passed.
- `cargo test -p or_cli --offline --test semantic_cli stylize_looks` → 1 passed.
- `flutter test --no-pub` → 946 passed, 6 skipped; `flutter analyze --no-pub` →
  No issues found.
- `cargo clippy --workspace --all-targets --offline -- -D warnings` → clean;
  `cargo fmt --all -- --check` → clean.

Clippy earned its place in this increment: a restore from a backup taken AFTER a
sabotage left `band_milli: glitch_band.unwrap_or(60)` in the committed arm, and
the only signal was `error: unused variable: band_milli`. A sabotage that leaves
no test red can still leave debris, and the linter is the lint for that.

## What is not claimed

A pixelate that snaps to a fixed screen grid rather than the composition's
pixels, and any look that needs a second frame — temporal VHS tracking, motion
blur accumulation. The matrix row keeps that sentence; the second is its own
missing row.

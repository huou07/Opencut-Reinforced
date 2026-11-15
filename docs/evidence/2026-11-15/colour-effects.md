# Eight more effects, each pinned to the arithmetic its name implies

Date: 2026-11-15. Revision before this round: `c603ba74`.
Scope: `crates/or_core/src/timeline.rs`, `crates/or_render/src/lib.rs`,
`crates/or_render/tests/effect_golden_frames.rs`, `crates/or_cli/src/commands.rs`,
`crates/or_app_bridge/src/api/{views,project}.rs`,
`apps/or_app/lib/{project,screens}/**`.

## Why

The closed effect set was four entries — brightness, contrast, saturation, blur.
The capability matrix had colour grading as `EXISTING_DEFICIENT` for exactly one
reason: **every grading control an editor reaches for was missing**, so a user
who wanted a warm look, a vignette or a sharpen had to leave OR.

Eight effects were added, each with the arithmetic its name implies:

| Effect | What it is | Why not the existing control |
|---|---|---|
| `Exposure { stops_milli }` | multiplier of 2^stops, ±4 stops | Brightness **adds** a constant, so it moves a shadow and a highlight by the same level. Exposure scales, which is what a camera does. |
| `Temperature { amount_milli }` | red up, blue down on the same pixel | One channel moving is a brightness control with a white-balance label. |
| `Tint { amount_milli }` | green down, red and blue up | The other white-balance axis. |
| `Vibrance { amount_milli }` | saturation weighted by existing chroma | Scaling every colour equally is `Saturation` under a second name; vibrance protects what is already vivid. |
| `Vignette { amount_milli }` | distance falloff from both axes | A row or column falloff fails one of the four corners. |
| `Sharpen { amount, radius }` | unsharp mask on premultiplied colour | Averaging straight-alpha colour makes a dark halo on every glyph edge, the same defect the blur had. |
| `Posterize { levels }` | quantisation to `levels` per channel | A naive `value / step * step` never reaches 255 and crushes white. |
| `HueRotate { degrees_milli }` | rotation around the luma axis | A tint masquerading as a rotation would break a full turn. |

## The decision that mattered

**Every effect is an arithmetic claim, so every effect got a golden frame that
states the claim.** Seven lanes in `crates/or_render/tests/effect_golden_frames.rs`;
each one is written so that the plausible wrong implementation fails it:

- exposure: `+1 000` doubles 32 → 64 and clamps 128 → 255, and leaves 0 at 0
  (an offset would leave 0 → 128);
- temperature: on mid grey, red rises a quarter and blue falls a quarter
  (a one-channel control fails);
- vibrance: a nearly-grey pixel gains more chroma than an already-vivid red
  (equal scaling fails);
- vignette: centre untouched, all four corners equal, edge midpoint between
  (a row- or column-only formula fails);
- posterize: four levels land on 0, 85, 170, 255 and white stays white
  (the naive formula fails);
- hue rotate: grey cannot change, a full turn returns red (a tint fails);
- sharpen: a flat interior does not move, the dark side of an edge darkens and
  the light side lightens (a sign error reverses it).

`exposure_is_a_multiplier_and_saturates_instead_of_wrapping` was **proven red**
by replacing the multiplier with an additive offset:
`left: [0, 0, 0, 255, …]` where `[100, 50, 25, 255, …]` is right.

## End-to-end proof

A unit test on a 2×2 array proves the formula, not the pipeline. Two effects were
measured in a **decoded exported file** as well:

- a flat `rgb(40, 40, 40)` clip with `--exposure 1000` exports as `0x50` (80) —
  exactly double;
- the same clip with `--vignette 4000` exports with the **centre pixel at 80**
  and the **corner at 0** — the falloff reaches the frame corner and leaves the
  middle alone.

## Reachability

An effect nobody can apply is not a capability. The path is complete:

- `or timeline set-clip-visual --exposure 1.5 --temperature 30 --vibrance 40
  --vignette 50 --posterize-levels 8 --sharpen-amount 50 --sharpen-radius 3
  --hue-rotate 45 --tint -20`;
- the bridge view carries all eight with an `update_*` flag each, so a caller
  that moves the picture never resets a grade;
- the inspector gained a **COLOUR AND LOOKS** section with all eight fields;
- `scripts/ui_scenarios/colour-grading.json` drives five of them through the GUI
  and the saved project is asserted to hold
  `exposure 1500`, `temperature 300`, `vibrance 400`, `vignette 500`,
  `posterize 8` — a UI assertion alone would not have proved that.

## Verified

| Check | Result |
|---|---|
| `crates/or_render/tests/effect_golden_frames.rs` | 14 passed (7 new) |
| `crates/or_core`, `or_render`, `or_cli` tests | all green |
| `scripts/ui_scenarios/colour-grading.json` | PASS 31/31 on macOS; saved project holds the five grades |
| `cargo clippy … -D warnings` | clean on `or_core`, `or_render`, `or_cli`, `or_app_bridge` |
| `flutter analyze --no-pub` | clean |

## Limits

- The new effects are **not** applied on the GPU: they run in the existing RGBA
  effect pass before compositing, which is what the four original effects do.
  Per-effect GPU cost is therefore the same class as brightness and is not yet
  measured separately for each one.
- `Sharpen` allocates one extra full frame; a pooled buffer would remove it.
- The grading workspace is an inspector section, not a separate scopes-and-wheels
  surface. Waveform/vectorscope display is still open in the matrix.
- Verified in the GUI on macOS only so far; the Rust rules run on all three hosts.

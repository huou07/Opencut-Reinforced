# Tone curves: a shape, not an offset

Date: 2026-11-16
Scope: `crates/or_core/src/tone_curve.rs` (new), `crates/or_core/src/timeline.rs`,
`crates/or_render/src/lib.rs`, `crates/or_render/tests/tone_curves.rs` (new),
`crates/or_app_bridge/src/preview.rs`, `crates/or_app_bridge/src/api/*`,
`crates/or_cli/src/commands.rs`, `apps/or_app/lib/screens/editor_inspector_panel.dart`.

## What was missing

The mission names "RGB/HSL curves" in the effects library (§5) and the capability
matrix recorded the gap as "what is missing is the grading workspace and `.cube`".
A curve is not a slider: an offset and a gain cannot bend a shape, and every
colourist's first move — hold the shadows, open the midtones, protect the
highlights — needs one.

## The decisions, and why

**Points, not a lookup table.** A curve is stored as the few handles a person
moved (`0:0,128:150,255:255`), interpolated on demand. A 256-entry table cannot be
edited after the fact and makes a project file unreadable.

**Monotone cubic, not Catmull-Rom.** An interpolating spline that overshoots makes
a gradient band in the *opposite* direction: between two rising points it can dip.
Fritsch–Carlson limits each tangent — flat at an extremum, otherwise the mean of
the neighbouring slopes capped at three times the smaller — so no segment leaves
the interval its endpoints define. The lane
`a_curve_never_overshoots_between_two_rising_points` was **proven red** by raising
the cap from 3× to 30×: `level 95 dropped from 217 to 216`.

**Four curves, master first.** `ToneCurves { master, red, green, blue }`, applied
master then per channel, because that is the order the work happens: shape the
picture, then correct the cast. Applying master last would let a channel
correction undo the shape.

**The order against everything else is the contract.** Curves run **after** the
effect stack (whose exposure and temperature are grades too, and a curve is the
last word on the shape) and **before** the transitions (a transition blends two
finished pictures, so a curve on the blend would be a curve on the join). The lane
`curves_run_before_a_transition_blends_not_after` measures this on a
fade-through-black: shape-then-blend gives 61, blend-then-shape gives 109, and the
test asserts 61 while also asserting the two are distinguishable. **Proven red**
by moving the curve call after the transition loop: `the curve must shape the
picture before the join`.

**An identity set is stored as absent.** A curve spelled `0:0,128:128,255:255` is
the identity, so a project that dragged a handle and put it back carries nothing
and pays nothing. `is_identity` samples all 256 levels rather than comparing two
points, because a three-point diagonal is not two points.

**The text form is the storage form.** The panel shows `0:0,128:200,255:255` and
the CLI takes the same string, so what the engine holds is exactly what a person
reads and a script can produce.

## The defect this round found with a real export

The first end-to-end measurement exported a flat `rgb(40,40,40)` frame with a
curve that maps 40 → 67 and read **`0x28` — unchanged**. Three causes in a row:

1. The `target/release/deps/or_app_bridge-*` binary was from the previous day
   (the rebuilt one has a different hash). Rebuilding the whole chain
   (`cargo build --release -p or_core -p or_render -p or_app_bridge --tests`) is
   mandatory, and this is the second time that trap has cost a measurement.
2. The project then failed to open with `project schema version 11 data is
   invalid` because the *old* binary did not know the `curves` field. Same cause.
3. The real defect: the RGBA branch of the compositor skipped processing when a
   clip had no effects and no transitions —
   `if clip.effects.is_empty() && transitions.is_empty() { None }`. A curve is
   processing, so a graded clip exported the ungraded frame while the panel showed
   the curve. This is the **third** instance of the same class (mask, chroma key,
   now curves): *a new per-layer decision is not implemented until every shortcut
   that skips the processor has been asked about it.*

The branch now asks a named predicate, `rgba_frame_needs_processing(clip,
transitions)`, and the lane `a_graded_clip_is_processed_even_with_no_effects`
**proven red** by restoring the old two-clause condition:
`a graded clip must be processed or it exports ungraded`.

After the fix, the same measurement reads **`0x43` (67)** — the value the curve
names.

## Where it is reachable

- Core: `ToneCurve`, `CurvePoint`, `ToneCurves` with `MAX_CURVE_POINTS = 16`;
  `VisualSettings::curves: Option<ToneCurves>` omitted from the file when absent.
- Renderer: `process_visual_rgba_graded(..., curves)`, which
  `process_visual_rgba_bypassed` delegates to with `None`, so every existing
  caller and test is unchanged.
- CLI: `timeline set-clip-visual --curve-master "0:0,128:150,255:255"` plus
  `--curve-red/-green/-blue`; a malformed pair says `input:output` rather than
  "arguments are invalid".
- Bridge: four text fields plus `update_curves`, so a caller that only moves a
  clip does not blank a grade it never mentioned.
- Inspector: a `TONE CURVES` section with a field per curve and a `Make linear`
  button; `Reset` clears them (`identity` sets `updateCurves: true`, which is the
  same lesson as the Reset-that-kept-eight-effects of 2026-11-15).

## Proven able to fail

| Claim | How | Failure text |
|---|---|---|
| The curve never overshoots | tangent cap 3× → 30× | `level 95 dropped from 217 to 216` |
| The master runs before the channels | (arithmetic pinned) | 200 → 100 → 25, asserted exactly |
| Curves run before a transition blends | curve call moved after the loop | `the curve must shape the picture before the join` |
| A graded clip is processed | the old two-clause condition restored | `a graded clip must be processed or it exports ungraded` |
| The curve reaches the exported frame | real export, decoded pixel | `0x28` unchanged → `0x43` after the fix |
| The CLI stores the shape typed | CLI round trip | points read back as `128 → 200` |
| The text form round trips | `format_curve` ↔ `parse_curve_text` | `0:4,128:150,255:250` |

Two of my own test drafts were wrong and were fixed rather than the code: the
midpoint of a line from 16 to 235 at input 128 is **126**, not 142 (I did the
arithmetic as if the input were 142), and the first `u8` monotonicity loop
panicked on `previous + 1` overflow.

## The GUI journey

`scripts/ui_scenarios/tone-curve.json` (27 steps, `hosts: [macos, linux,
windows]`): new project → import → insert → select → scroll to
`inspector-visual-curve_master` → type `0:0,128:200,255:255` and
`0:0,255:160` for blue → Apply → save → read the project:
`curves.master.points.1.input == 128`, `.output == 200`,
`curves.blue.points.1.output == 160`. **PASS on macOS and Debian, 27/27 on both** (the journey predates the Windows host recovery and is not re-claimed for Windows). The screenshot
reads `Tone curves • Saved` and shows the `Master` field and `Make linear`.

## Limits

- The curves are 8-bit because the frame path is 8-bit RGBA. A 16-bit grade would
  be a different pipeline, not a different constant.
- No curves UI graph yet — a text field over the pair list. It is honest (the
  storage form is the shown form) and it is not a curve editor.
- No LUT (`.cube`) support yet; that is the other half of the grading gap.
- The Windows GUI journey has not run (Task Scheduler there will not start a task,
  and SSH would be session 0). What *is* verified there:
  `cargo test --workspace` **1 108 passed / 0 failed / 33 ignored** at
  `241a55ec`, which includes the 8 core curve lanes, the 7 renderer lanes, the
  bridge predicate lane and the CLI round trip.
- Gate counts after this round: Rust **macOS 1 162 discovered / 1 129 passed**,
  **Debian 1 161 / 1 128**, **Windows 1 141 / 1 108**, all 33 ignored. Flutter is
  unchanged at 653 on macOS.
- One Debian full-workspace run crashed with `SIGSEGV` inside `blend_modes`
  (`signal: 11`) after six of ten lanes passed; three isolated re-runs passed
  10/10 and a second full run passed 1 128/0. It is recorded here rather than
  dismissed: a GPU test binary that segfaults once in a full run is a real
  observation, and the lanes it touches are the WGPU paths an intermittent driver
  fault would hit first. Not reproducible on demand, so not fixed.

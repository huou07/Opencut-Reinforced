# Motion blur is a streak, and the matrix's one word hid two capabilities

Date: 2026-11-17
Revision: `ca6d3001` + this round

## What the matrix said, and what it was hiding

`docs/reference/capability-matrix.md` carried one row:

```
| Motion blur | **MISSING** | — | |
```

That row is two different capabilities under one name, and they cost wildly
different things:

- **A directional streak** — a line-shaped kernel applied to the one frame the
  renderer holds. This is what an editor's "motion blur" control means, and what
  a person reaches for when a clip's motion looks stepped.
- **Temporal accumulation** — integrating several frames weighted by a shutter
  interval. This needs frames the timeline may not contain: a clip can be cut,
  frozen, reversed or speed-ramped, and the frame before the cut is a different
  source. It is a different feature with a different data requirement, and calling
  a streak "motion blur" without saying which one it is would be exactly the kind
  of half-truth the mission's UI rules forbid.

This round builds the first and **classifies the second as still open**. The matrix
row now says so instead of one word.

## The decisions

**The streak is centred on the subject.** A shutter open for a fixed time smears
the subject an equal distance on both sides of where it was at the midpoint of the
exposure. The first version of my own lane asserted that a rightwards streak must
not reach behind the subject — and it failed, because the code was right and the
assertion was wrong. A one-frame streak cannot know which way the subject was
going, so the angle decides **orientation, not travel**, and the UI label says
"Blur angle" rather than "Direction".

**The distance is authored against the composition.** `distance_milli` is
milli-pixels *of the composition*, scaled into the surface exactly like a blur
radius, so the same value looks the same in the viewer and at full export size and
in a half-size proxy. Bounded at `MAX_MOTION_BLUR_DISTANCE_MILLI = 64_000`
(64 px), because a longer streak is a stylised smear and the directional blur
entry is the right tool for that.

**The kernel averages premultiplied colour**, for the same reason `GaussianBlur`
does: averaging straight-alpha RGB drags every transparent neighbour's zero into
the result, so an opaque subject beside empty space dims instead of staying lit.

**A zero distance is the identity at every angle**, and the catalogue entry ships
a *visible* default (8 px). The catalogue's own lane caught this immediately —
`every_entry_changes_the_picture_at_its_own_default` failed with
`motion_blur would apply and do nothing` while the entry carried a zero distance.

## A defect the wiring found: the kind table is three places

Adding a kind means touching `effect_kind_code` (numbers it), `effect_from_view`
(builds it) and `effects_from_view` (walks it to append a new one). The walk was
`for kind in 1..=12`, so the new kind was **editable in the inspector and never
appended**: Apply reported success, the project held `effects: []`, and the journey
failed at the save assertion. That is the worst shape a defect can take — the
control works, the value is read, and the result silently is not there.

Fixed by naming the bound (`const LAST_EFFECT_KIND: u8 = 13`) and pinning the table
with a lane:

`crates/or_app_bridge/src/api/project.rs::every_kind_the_writer_knows_is_appended_by_the_loop`
asserts that the number of distinct kind codes equals `LAST_EFFECT_KIND`, that no
two kinds share a code, and that every code is inside the loop's range.
**Proven red** by setting `LAST_EFFECT_KIND = 12`:

```
assertion `left == right` failed: the table has [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13] but LAST_EFFECT_KIND is 12
```

A second lane I drafted for this file was deleted rather than kept: it asserted
`effect_kind_modified(&base, kind) == false || kind <= LAST_EFFECT_KIND`, which is
true of any input. A tautology in a test file is worse than no test, because the
count goes up.

## The picture, measured

`crates/or_render/tests/effect_golden_frames.rs::a_streak_smears_along_its_own_axis_and_nowhere_else`:

| claim | how it is measured |
|---|---|
| a horizontal streak reaches beside the subject | a 9×1 row with the third pixel lit; the smear lands on 3 and on 1 or 2 |
| a horizontal streak does not reach past its own length | pixels 5 and 6 stay black |
| a **vertical** streak does not move a single-row picture | the row comes back byte-identical, which is the claim that pins the axis |
| a zero distance is the identity | byte-identical at 90°, where a real streak would have changed the row |

**Proven red** by removing the half-length centring (`let half = 0.0`): the lane
fails, because the smear then reaches only forwards and the "equal distance before
the subject" claim is false.

`::a_streak_keeps_an_opaque_pixel_lit_beside_empty_space` asserts that the
brightest pixel after a streak over transparent black still reads above 80; a
straight-alpha average drives it toward zero along with its alpha.

## The way in, without the CLI

| surface | where |
|---|---|
| Inspector | `MOTION BLUR` row: `inspector-visual-motion_blur_distance` (px) and `inspector-visual-motion_blur_angle` (°) |
| Effect library | catalogue entry `motion_blur`, category Transform, default 8 px, tags include `streak`, `smear`, `speed` |
| CLI | `timeline set-clip-visual --motion-blur-distance N --motion-blur-angle N` (either flag alone works; a distance alone means horizontal) |
| Track menu | the existing track effect dialog lists it, because the catalogue is shared |

The distance field refuses a value past 64 px locally (`_boundedPixelsToMilli`)
rather than letting the command reject it, and it refuses rather than clamping: a
silently shortened streak is a picture nobody asked for.

## Journey

`scripts/ui_scenarios/motion-blur.json` — 24 steps, `hosts: [macos, linux,
windows]`. New project → import → insert → select the clip → scroll to the motion
blur row → type 9 px and 30° → Apply → save → three `expect_file_json` assertions.

**PASS 24/24 on macOS**, and the saved project holds:

```json
"effects": [{ "kind": "motion_blur", "value": { "distance_milli": 9000, "angle_milli_degrees": 30000 } }]
```

**Proven red** by deleting the `13 =>` arm of `effect_from_view`:

```
step 21 (expect_file_json) wrong_value: None - expected project.timeline.tracks.0.clips.0.settings.value.effects.0.kind to be motion_blur but it is null
```

Three of my own assertions had to be corrected before the journey was honest, and
each is worth recording because the same three mistakes are available to anyone
writing a journey here:

1. `settings.visual.…` — clip settings are a tagged union, so the path is
   `settings.value.…`. The engine's own snapshots print `visual` and `audio` as
   the union's *components*, which is where the wrong path came from.
2. `label_regex: "^Saved$"` — the top bar's save state is a composed string, not
   a bare word. Every other journey uses `Saved` unanchored.
3. `effects.0.id` — the stored shape is the effect's own struct, so the field is
   `effects.0.kind` and the parameter is `effects.0.value.distance_milli`.

## Gates

| gate | result |
|---|---|
| `cargo test --workspace` — macOS **1 235 / 0 / 35**, Windows **1 214 / 0 / 35** (`RESULT exit=0`, log's first line `4d82dd5d`) | three hosts |
| `or_app_bridge --lib` | 136 tests, 0 failed |
| `or_core` | 522 passed |
| `or_render --test effect_golden_frames` | 20 passed |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 errors |
| `flutter analyze --no-pub` | clean |
| `flutter test --no-pub` | **679 / 679** |

## Limits, stated rather than implied

- **Temporal accumulation is not implemented** and the matrix says so. A shutter
  that integrates several frames needs a decoder contract the timeline can honour
  across cuts, freezes and speed ramps; that is a separate slice with its own
  spec, not a parameter on this one.
- **The journey ran on macOS and Debian**, both PASS 24/24. Windows has the Rust
  lanes at this revision; the interactive journey has not been run there for this
  slice, and that is a gap in evidence rather than a claim of parity.
- The streak samples with nearest-neighbour taps. A bilinear tap would be softer
  and cost four reads per sample; nothing measured says the softness is worth it,
  so it is not done.

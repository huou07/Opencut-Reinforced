# Adjustment layers: a layer that has no picture

Date: 2026-11-16
Status: **IMPLEMENTED for the packed (RGBA) path. The NV12 export path refuses it
with an explicit error rather than shipping an ungraded frame.**

## What was built

A clip can now be a **layer kind** rather than a picture. `VisualSettings.adjustment`
is a flag, omitted from the file when false so a project written before this opens
unchanged. When set:

1. Everything composited **below** the layer becomes one picture.
2. That picture is graded by the layer's own chain — effects, curves, colour
   wheels, lookup table — with its `opacity` shaping the result.
3. The graded picture becomes the backdrop for everything above it.

The layer draws nothing of its own. A stack of only adjustment layers is blank,
which the first lane asserts rather than assumes.

## Where the work happens

`crates/or_render/src/lib.rs`:

- `CompositorLayer::Adjustment(AdjustmentLayer<'_>)` — a stack **boundary**, not a
  draw call. The draw path refuses it (`InvalidSourceFrame`), because
  `composite_layers` splits the stack before the draw path is reached.
- `fn composite_segmented` walks the stack, composes each segment up to the next
  boundary, grades the result, and passes it to the next segment as an ordinary
  opaque base layer. A stack with no boundary is **one pass and costs exactly what
  it did**, which is why every existing project is unaffected.
- `fn grade_adjustment` calls the **same** `process_visual_rgba_fully_graded` a
  clip's own grade calls, so an adjustment layer cannot become a second definition
  of what a grade is. What differs is only where the pixels came from.
- Partial `opacity` mixes on the pixels, because there is no draw for the layer
  shader to mix.

## The shape, decided by a release build

The first measurement said the CPU shape cost **+31.20 ms per adjustment layer per
frame** and was therefore unusable. That was a **debug build**. Re-measured in
release:

| measurement | debug | release |
|---|---|---|
| a no-op 1080p grade | 25.50 ms | **0.21–0.25 ms** |
| CPU backdrop shape | 33.5–35.2 ms | **7.04 / 7.04 / 8.04 ms** |
| extra GPU compose | 3.59–5.27 ms | 3.57–5.57 ms |
| surcharge per layer per frame | 28–32 ms | **3.13 / 3.13 / 4.47 ms** |

The 100× gap is the grade: per-pixel `Vec<u8>` loops over 2 073 600 pixels are what
a debug build does not optimise, while the composite is GPU work. In release the
two shapes **cost the same**, so the CPU shape wins: its arithmetic already exists
and is already covered by lanes, where a WGSL reimplementation of twelve effects,
four curves, three wheels and a lookup table would be a new divergence surface only
an export would reveal.

## The NV12 path, and the seventh shortcut

The first cut refused an adjustment-layer stack in both NV12 entry points rather
than shipping an ungraded frame. It now implements the eager one:
`nv12_from_rgba` uploads the graded picture and runs the **same**
`begin_texture_nv12` the direct path uses, so there is one implementation of
RGBA-to-NV12 and an adjustment layer cannot convert differently from every other
frame. `composite_layers_nv12_pending` still refuses: its contract is "return
immediately", and a host-side grade has to wait for its backdrop, so blocking
inside it would be a lie. The export falls back to the eager call for those frames
(`crates/or_app_bridge/src/preview.rs`), which costs one wait per grade layer
instead of losing the grade.

**The shortcut defect, for the seventh time in this mission.** `clip_covers_output`
already refused an adjustment layer, and the first export still delivered
**(0, 0, 0)** — because the NV12 export has a *second* shortcut the predicate never
guarded: `covers_canvas_clip_at(...).or_else(...)` handed the decoder's planes
straight to the encoder, bypassing the compositor. It now asks:

```rust
.filter(|clip| !clip.adjustment && clip_covers_output(clip))
```

That fix also revealed the real shape of the bug, because with only the guard in
place the two-layer probe read **80** and looked correct for the wrong reason: the
upper picture layer covered the frame anyway. The case that proves it is a layer
with **nothing under it** — an adjustment layer alone must deliver black. With the
guards removed it delivered **40**, its own decoded source.

## Reachable, not just testable

- **CLI**: `timeline set-clip-visual --clip ID --adjustment`, a valueless flag
  (a `--adjustment false` would read as a third state). Verified round trip: the
  project file holds `adjustment: true` with `effects: [exposure]`.
- **Bridge**: `ProjectTimelineVisualSettingsView.adjustment` plus
  `update_adjustment`, so a panel that only moves the picture cannot turn a grade
  layer back into a clip. FRB regenerated.
- **Inspector**: a switch on the layer's own panel, keyed `inspector-adjustment`.
  **It had to move to the top of the panel**, not stay beside OPACITY: the list is
  built lazily, and at 900 px the panel had not built a row that far down, so
  `scroll_until` never found it. The fix is the right UX as well — a transform and
  a crop on a layer with no picture of its own either do nothing or do something
  surprising, so the kind is answered before anything that depends on it.

## Tests, each proven red first

| Claim | Lane | Red by |
|---|---|---|
| an adjustment layer draws no picture; its grade reaches the picture below | `crates/or_render/tests/adjustment_layer.rs::an_adjustment_layer_grades_the_picture_under_it_and_draws_nothing` | ignoring the boundary: `the grade must reach the picture below it: 40 -> 40` |
| a layer **above** it draws over the *graded* backdrop | `::a_layer_above_the_adjustment_draws_over_the_graded_backdrop` | the same: `the layer above must see the graded backdrop: 120 -> 120` |
| the flag persists through the panel | `scripts/ui_scenarios/adjustment-layer.json` (27 steps) | not writing the flag: `expected … adjustment to be true but it is null` |
| the delivered file carries the grade, the same clip as a picture layer is unaffected, and a layer with nothing under it is black | `scripts/acceptance_adjustment.py` | removing the shortcut guards: `an adjustment layer with nothing under it: (40, 40, 40), expected (0, 0, 0)` |

The acceptance script drives the real CLI, the real release exporter and the real
file: base 40 → **80** with one stop, the same clip as a picture layer → **80** from
its own exposure, and an adjustment layer alone → **(0, 0, 0)**.

`--adjustment` took a value after this: the first version was a bare flag, which
reads well and **cannot be undone** — the panel's switch could turn a grade layer
back into a picture layer and the CLI could not. `--frozen` and `--reversed`
already take `true|false` here.

The first lane uses **exposure**, not brightness, because exposure is a multiplier:
an offset would lift black, and "draws no picture of its own" would then have to be
argued instead of measured.

## Three hosts

| Host | `adjustment_layer` lanes | Journey | Acceptance script | Rust |
|---|---|---|---|---|
| macOS M5 | 3/3 PASS | PASS 27/27 | PASS (80 / 80 / 0) | 1 221 / 0 failed / 35 ignored |
| Debian i5-13500T | 3/3 PASS | PASS 27/27 | not run (needs a release exporter build there) | — |
| Windows Core 5 120U | — | PASS 27/27 (scheduled task, interactive desktop) | not run | — |

## Limits

- The NV12 export path is refused, not implemented (above).
- An adjustment layer's `mask` is **not** carried into the grade. A CPU mirror of
  the WGSL mask coverage would have to be written and parity-tested, and a mask
  field that is silently ignored is exactly the failure this mission names. The
  field is absent from `AdjustmentLayer` until that exists.
- An adjustment layer grades the **video** stack. Text layers are appended after the
  video layers, so a title drawn over an adjustment layer is currently *above* the
  grade — correct for a grade that means "what is under this layer", but a project
  that puts a caption track between two video tracks will not see the interleaving
  the timeline shows. Recorded as the next scope decision rather than papered over.

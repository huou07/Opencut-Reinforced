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

## The gap this leaves, stated rather than hidden

`composite_layers_nv12` and `composite_layers_nv12_pending` **refuse** a stack with
an adjustment layer, returning `RenderError::AdjustmentLayerNv12Unsupported`
("an adjustment layer cannot be read back as NV12 yet; render it packed"). An
explicit error rather than an ungraded frame: an export that silently dropped a
grade would be a wrong picture with nothing to notice. Converting the graded RGBA
picture to NV12 is the next slice.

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

The first lane uses **exposure**, not brightness, because exposure is a multiplier:
an offset would lift black, and "draws no picture of its own" would then have to be
argued instead of measured.

## Three hosts

| Host | `adjustment_layer` lanes | Journey | Rust |
|---|---|---|---|
| macOS M5 | 2/2 PASS | PASS 27/27 | 1 220 / 0 failed / 35 ignored |
| Debian i5-13500T | 2/2 PASS | PASS 27/27 | — |
| Windows Core 5 120U | — | PASS 27/27 (scheduled task, interactive desktop) | — |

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

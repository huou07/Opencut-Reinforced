# A drawing that stays editable

Date: 2026-11-26

Capability matrix row 126 read `SVG import as editable vector layer | PARTIAL |
companion gltf/svg paths | rasterised, not editable`. The gap was one function
and one absent value.

## What was there

`crates/or_app_bridge/src/api/project.rs::rasterize_if_vector` called
`or_media::svg::rasterize` and wrote `<stem>.png` into the vector cache, then
imported that PNG as ordinary media. The rasteriser only ever SHRANK (`scale =
(edge / max(w, h)).min(1.0)`), so a 64 px icon stayed 64 px and a large logo
arrived at 4096 px; either way it arrived as pixels. Nothing in the project could
hold a drawing: `MotionNodeKind` was `Group`, `Text`, `Rectangle`, `Ellipse`,
`Arrow`, `Image`, with a comment noting `Polyline` from ADR 0007 was
"renderer-gated and deliberately absent".

So "make it editable" was not a UI gap. There was no value in the schema that
could describe a shape that is neither a rectangle nor an ellipse.

## What was built

- `MotionNodeKind::Path` and `MotionNode.path: Option<MotionPath>`, schema
  **version 5**. A path is typed segments (`move_to`, `line_to`, `quad_to`,
  `cubic_to`, `close`) plus a `fill_rule`; not an SVG `d` string, because a string
  needs a parser at render time and gives an editor nothing to move.
- `crates/or_motion/src/svg.rs::scene_from_svg` — the importer, on `usvg` 0.49,
  the same crate `or_media` already carries through `resvg`.
- `crates/or_render/src/motion_path.rs` — the drawn path: scanline fill honouring
  the fill rule, then a stroke.
- `or motion from-svg` (CLI), `motion_scene_read` accepting a `.svg` (bridge, so
  the window opens a drawing the same way the CLI writes one), and the editor
  naming the kind **Drawing**.

## The measurements that shaped it

The renderer is a CPU canvas with straight-alpha pixels, so each of these is a
named pixel, not an impression.

| Question | Answer |
|---|---|
| Does a closed path's interior fill? | `(24,24)` is `[255,0,0,255]` inside an 8..40 square; `(2,2)` and `(50,50)` stay `[0,0,0,0]` |
| Is an UNCLOSED path filled? | no — the same square without `close` leaves `(24,24)` clear |
| Does `even_odd` differ from `nonzero`? | in the overlap of two squares drawn the same way: `nonzero` inks `[255,0,0,255]`, `even_odd` leaves `[0,0,0,0]`; outside the overlap both ink |
| Are curves curves? | a cubic bulging to y = 16 inks `(32,16)` and leaves the baseline `(32,40)` clear |
| Does a 20000x10000 document clamp? | canvas becomes 8192x4096 and the rectangle's own bounds become 8192 wide — clamping without scaling would draw the artwork off the frame |
| What does a filter cost? | nothing in the scene; the shape is kept and `"a filter was left out"` is reported |
| What does a gradient cost? | the shape is dropped rather than filled with a guessed colour; a document of only gradients is refused with `gradient fill became a flat colour` |

## Sabotages proven red

Sixteen mutants, each reverted from a backup; every one turned at least one lane
red. The two that stayed GREEN first and what that taught:

| Mutant | Result |
|---|---|
| canvas clamp dropped (`let scale = 1.0`) | red: the 20000 px fixture imports unclamped |
| geometry scale dropped in `place` | red: geometry not scaled with the canvas |
| filter note dropped | red: the dropped list comes back empty |
| gradient reported as black instead of dropped | red: two lanes, an invented colour |
| `visibility` guard deleted | **GREEN at first** — see below; red once the fixture used the right attribute |
| fill skipped | red: four pixel lanes |
| `even_odd` treated as `nonzero` | red: the overlap inks |
| every contour treated as closed | red: an open path fills, and the curve's apex moves |
| `CURVE_SUBDIVISIONS` = 1 | red: the arc becomes a straight line |
| node position ignored | red: the moved square stays at its authored corner |
| `is_visible` removed but fixture used `display="none"` | **GREEN** — `usvg` drops `display:none` while parsing, so the guard was never reached |
| start-segment rule dropped | red (`MOTION_PATH_WITHOUT_START`) |
| coordinate bound dropped | red (`MOTION_PATH_COORDINATE_INVALID`) |
| a size allowed on a path | red (`MOTION_PATH_WITH_SIZE`) |
| geometry allowed on a non-path | red (`MOTION_PATH_ON_NON_PATH`) |
| `resolve_node` drops the path | red: the instruction arrives with no geometry |
| SVG routed to the JSON reader | red: two lanes, `MOTION_SVG_UNREADABLE` |
| `path` kind labelled `image` | red: the node view says `image` |
| editor box anchored on position, not geometry | red: the box sits at (100,50) instead of (140,80) |
| CLI dropped list emptied | red: the answer claims nothing was lost |

The `visibility` row is the interesting one. The first version of the lane used
`display="none"` and the guard's deletion stayed green; the guard was then briefly
deleted as "unreachable", which turned the lane red because the fixture had by
then been changed to `visibility="hidden"`. The two attributes are not the same
thing: `display:none` is filtered while `usvg` parses, `visibility:hidden` leaves
the element in place with a flag. The lane now uses the attribute the importer
actually reads, and the function carries a comment saying so — a lane green under
a mutation is a statement about the fixture before it is a statement about the
code.

## Preview and export agree by construction

`CURVE_SUBDIVISIONS` is a fixed 16 rather than an adaptive tolerance. An adaptive
flattener produces output that depends on how large a shape happens to be drawn,
which would make a still and a rendered frame disagree about the same scene. Two
renders of the same scene are asserted byte-identical, and the frame helper
agrees with the rasteriser's own entry point.

## Where it lives

- `crates/or_motion/src/lib.rs` — the schema: `MotionPath`, `MotionPathSegment`,
  `MotionFillRule`, `MotionPath::bounds`, and eight validator codes
- `crates/or_motion/src/svg.rs` — the importer and what it dropped
- `crates/or_motion/src/edit.rs` — the editor box anchored on the geometry, and
  the strokeable-not-resizeable rule
- `crates/or_render/src/motion_path.rs` — flatten, scanline fill, stroke
- `crates/or_cli/src/commands.rs::run_motion_from_svg` — `or motion from-svg`
- `crates/or_app_bridge/src/api/motion_library.rs::motion_scene_read` — one entry
  point for `.ormotion.json` and `.svg`
- `apps/or_app/lib/motion/motion_scene_editor.dart` — the kind named Drawing
- ADR [0017](../../adr/0017-a-vector-path-node-and-schema-version-5.md)

## What is still not claimed

- No SVG export and no round trip; the relationship is one-way.
- A gradient, pattern, clip path, mask, embedded image and text are reported and
  discarded, not reconstructed.
- SVG animation (SMIL, script) is not read, in keeping with ADR 0007's
  procedural isolation.
- The media importer still rasterises a `.svg` under 4096 px: a clip on the
  timeline is a picture of the artwork, and this increment is about the editable
  drawing path, not about removing the picture path.
- A path cannot be resized by a handle. It is scaled, and the validator refuses a
  `size` on one so the refusal is visible rather than silent.

# 0017 — A vector path node, and schema version 5

Status: Implemented (schema version 5, 2026-11-26)

Date: 2026-11-26

## Context

An imported SVG was rasterised at the door: `rasterize_if_vector` in
`crates/or_app_bridge/src/api/project.rs` turned the file into a PNG under the
vector cache and imported an ordinary image. The app shipped that behaviour on
2026-11-09 because the FFmpeg profile has no SVG decoder, and it was the right
call for a logo placed on a timeline. It is the wrong answer to "import this
drawing and change its colour", which is what the capability matrix records as
`SVG import as editable vector layer | PARTIAL | rasterised, not editable`.

A raster is not editable at all: every shape becomes pixels, and the only
operations left are the ones a picture supports. The scene model had no way to
hold a drawing either — `MotionNodeKind` was `Group`, `Text`, `Rectangle`,
`Ellipse`, `Arrow`, `Image`, and the comment on it said `Polyline` from ADR 0007
is "renderer-gated and deliberately absent". So the gap was not a missing
convenience: there was no value in the schema that could represent a shape that
is neither a rectangle nor an ellipse.

## Decision

- `schema_version` becomes **5**. Versions 1–4 keep parsing and render exactly
  as they did, because the new field is optional and its absence means "not a
  path".
- A node gains `MotionNodeKind::Path` and an optional `path: MotionPath`.
- A path is a list of TYPED segments — `move_to`, `line_to`, `quad_to`,
  `cubic_to`, `close` — each carrying numbers, plus a `fill_rule`
  (`nonzero` or `even_odd`). It is not an SVG `d` string. A string would need a
  parser at render time, would be a second place for a coordinate to be
  malformed, and would give an editor nothing it can move: a typed segment is a
  value a UI can edit and a validator can bound.
- A path carries NO size. Its extent is its geometry, and the validator refuses
  a `size` on one (`MOTION_PATH_WITH_SIZE`) rather than ignoring it, because a
  value that silently does nothing is the defect this codebase refuses. A shape
  that needs to be bigger is scaled.
- Bounds include the CONTROL POINTS, so the box is never smaller than the ink.
  That makes it usable for a selection outline and for culling, at the cost of
  sometimes being larger than the drawn curve.
- The importer lives in `or_motion` (`crates/or_motion/src/svg.rs`) and parses
  with `usvg` 0.49 — the same crate `or_media` already carries through `resvg`,
  so the tree gains no second SVG implementation and no second interpretation of
  the format.
- The importer keeps outlines, flat colours, fill rules and strokes. It DROPS
  filters, gradients, clip paths, masks, embedded images and text, and reports
  each once. It does not approximate: a gradient fill becomes nothing rather
  than a colour somebody guessed, and a shape with nothing left to draw is not
  emitted at all.
- Curves are flattened at a FIXED subdivision count (`CURVE_SUBDIVISIONS = 16`),
  not an adaptive tolerance. An adaptive tolerance makes the output depend on how
  large a shape is drawn, and this project requires the preview and the export to
  agree pixel for pixel on the same scene.
- A path is strokeable and NOT resizeable in the editor
  (`MotionNodeBox::is_strokeable` / `is_resizeable`). Offering a resize handle
  that wrote a size nobody reads would be the silent no-op the size refusal
  exists to prevent.

## Rejected alternatives

- **Keep rasterising and let the user re-import to edit.** The thing a person
  wants from an imported logo is to change it; a round trip through the original
  file is not an edit.
- **Store the `d` attribute verbatim.** Cheapest to write and the worst to use:
  no editor can move a point in a string, and every consumer would need an SVG
  path parser of its own.
- **Approximate a gradient with its first stop.** A picture that is wrong in a
  way nobody can see is worse than a report saying the shading was left out.
- **Adaptive flattening.** Better curves for less work, at the cost of a scene
  that renders differently at different sizes — which breaks preview/export
  parity, the rule that made the easing solver bisection.
- **A separate `polygon` kind for straight-edged shapes.** One drawing rule beats
  two: rectangles and circles from an import are paths too, so an editor has one
  kind to move a point in.
- **A second import verb for `.svg`.** The scene reader already opens a
  `.ormotion.json`; it now opens a `.svg` through the same entry point, because a
  user should not have to know which of two controls a file belongs to.

## Consequences

- `MAX_MOTION_PATH_SEGMENTS` 4096, `MAX_MOTION_PATH_COORDINATE` 100 000,
  `MAX_SVG_BYTES` 4 MiB, `MAX_SVG_CANVAS_EDGE` 8192 bound the work an untrusted
  document can ask for, and a document past the byte limit is refused BEFORE it
  is parsed.
- `or_motion` depends on `usvg` and `tiny-skia-path`. Both are already in the
  lock file through `or_media`; `usvg` is taken with `default-features = false` so
  the tree gains no font database and no font shaping for a drawing.
- An imported drawing is a scene like any other: it validates, it renders
  through the same rasteriser, it materialises through the same encoder, and its
  import is reproducible from its bytes (the scene id is derived from them).

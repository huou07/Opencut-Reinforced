# Specification — MotionScene

Status: READY
Last reviewed: 2026-12-22

Scope: the `.ormotion.json` document, its validation and evaluation, the raster
path from a scene to a still or a video file, and the bounds that keep an
untrusted scene finite. It does not govern the reusable motion-asset library
([motion-assets.md](../../../features/motion-assets.md), ADR 0010) or the
compositor that carries the materialised clip
([renderer spec](../../components/renderer/spec.md)).

Owning documents: [motionscene.md](../../../features/motionscene.md).
Rationale: [ADR 0007](../../../adr/0007-declarative-motion-scenes-and-procedural-isolation.md);
schema additions [ADR 0012](../../../adr/0012-scene-typography-schema-v2.md),
[ADR 0013](../../../adr/0013-scene-shape-style-schema-v3.md),
[ADR 0014](../../../adr/0014-motion-easing-curves.md).
Implementation: `crates/or_motion` (document, parse, validate, inspect),
`crates/or_render/src/motion.rs` (raster and frame iteration),
`crates/or_app_bridge/src/api/motion.rs`, `crates/or_cli` (`or motion …`).

## Purpose

Turn source-shaped or hand-written scene data into a short, deterministic
illustration that can be previewed, materialised, inserted as an ordinary clip and
exported — with no executable payload and no model call.

## User-visible behaviour

- The Motion panel lists starters and saved assets, previews a scene as a still,
  edits typography and shape style through typed operations, and inserts the
  result as a video clip.
- Opening a `.ormotion.json` inspects and validates it; an invalid scene reports
  its diagnostics instead of rendering something approximate.
- A materialised clip behaves like any other clip: trim, split, move, save,
  export.
- Re-rendering never silently replaces a canonical media item.

## Requirements

- **R1** A scene is declarative and non-executable: no script, shader, HTTP,
  environment, glob, shell, provider or hidden font lookup, and evaluation makes
  zero model calls.
- **R2** The envelope is `format`, `schema_version`, a UUIDv4 `scene_id`, `name`,
  exact `duration`, `canvas`, typed `assets`, `nodes`, `animations` and an
  optional `camera`. Schema 6 is current; version 1 to 5 documents still parse
  and render identically.
- **R3** Time is non-negative finite rational on a half-open `[0, duration)` local
  timeline with exact-time random access.
- **R4** The primitive set is closed: `Group`, `Text`, `Rectangle`, `Ellipse`,
  `Arrow`, `Image`. A kind the renderer cannot draw is rejected, never accepted
  and ignored.
- **R5** Animation is typed (translation, scale, rotation, opacity, bounded
  geometry, supported fill/stroke) with a small named easing set plus an optional
  CSS-style cubic-Bézier `easing_curve` `[p1x, p1y, p2x, p2y]` whose x components
  stay in `0..=1`. A malformed curve is refused with `MOTION_INVALID_EASING_CURVE`.
- **R5a** A keyframe MAY carry its own `easing` and `easing_curve`, which govern the
  segment STARTING at it; absent keys fall back to the animation's. A malformed
  keyframe curve is refused at the keyframe's own path
  (`/animations/N/keyframes/M/easing_curve`), and the rule and its sentence are the
  same ones the animation's curve is held to. Schema version 6; versions 1–5 render
  identically because neither key is required.
- **R5b** A Lottie document, plain `.json` or a `.lottie` container, MAY be READ into
  a scene: a shape layer becomes typed nodes, its transform becomes tracks, and its
  per-segment handles become the curves R5a allows. A `.lottie` container is a zip and
  is opened through the SAME entry point as the document — a caller never has to know
  which of the two it holds, and the animation inside is bounded before it is read. A
  layer kind a scene cannot express is left out and NAMED once in the answer; a
  document where everything is left out is refused with those reasons rather than
  imported empty. A file that is neither is refused with `MOTION_LOTTIE_UNREADABLE`.
- **R6** The named easings are `linear`, `ease_in`, `ease_out`, `ease_in_out`,
  `ease_out_back`, `ease_out_bounce`; the last two are closed-form so evaluation
  stays deterministic and overshoot needs no simulation step.
- **R7** The optional camera carries `pan_x`, `pan_y`, `zoom` (0.25–4) and
  `rotation_degrees` keyframes with the same easing set; absent camera means
  identity, and an asset may carry the camera body.
- **R8** Text uses the shared bundled-font path: ASCII defaults to Inter, a line
  containing non-ASCII defaults to Be Vietnam Pro. Only the two bundled OFL faces
  exist and a scene cannot name a font it does not ship. Per-node typography
  (`font`, `font_weight`, `text_align`, `line_height`, `letter_spacing`) is edited
  only through typed operations; absent fields keep the earlier behaviour.
- **R9** A text node's `size` is an explicit box: width caps the measured line,
  height bounds the block, the block anchors at the box top. Without a box the
  line is measured against the canvas and shrunk (to no less than 60 % of the
  requested size) or wrapped before rasterising.
- **R10** A rectangle may set `corner_radius` (clamped to half the shorter side
  when drawn) and any shape a two-stop `gradient` replacing its flat fill across
  the node's own box; out-of-range values are refused
  (`MOTION_INVALID_CORNER_RADIUS`, `MOTION_INVALID_GRADIENT`) and a non-shape is
  refused with `MOTION_EDIT_NOT_SHAPE`.
- **R11** Image nodes draw a decoded PNG asset resolved relative to the scene file
  with a 16 MiB encoded / 64 megapixel bound; a missing image keeps a visible
  placeholder.
- **R11a** An asset MAY be a numbered SEQUENCE rather than one still: a folder
  named by `path` plus `count`, a rate and a `pattern` holding exactly one
  `%0Nd` conversion. An image node draws the frame its scene TIME selects, and
  the selection happens where the instruction is built rather than in the
  rasteriser, so a renderer never has to know what time it is. A time past the
  end holds the LAST frame; a missing frame is a refusal naming the file; the
  aggregate decoded pixels of one sequence are bounded separately from a single
  frame's, because frames are decoded together — and that bound MUST admit the
  companions' own default output, which is how it was found to be wrong: 90 frames at
  1280×720 is 82.9 megapixels and the first bound was 64. This is how an animation from a
  tool the product does not embed reaches a scene: the scene holds what the tool
  PRODUCED, not the tool (ADR 0026). A FOLDER of such frames is imported as one
  asset (`MotionLibrary::import_sequence`), and the panel derives the pattern and
  the count from ANY frame the person picks (`siblingsOf`) with ONE directory
  read, because the digits in the name already say both. A folder numbered from
  ONE — which `ffmpeg`'s own `frame-%04d.png` output is — imports as a scene
  numbered from zero: the model's first frame is `file_name(0)`, and renumbering
  at the import is what lets one convention be the model's while the other
  remains the tool's. The count is the length of the CONTIGUOUS run from the
  first index, and a folder with a gap MUST be refused by name before the
  import, because an asset is `count` frames from `first` and the reader asks
  for them one number at a time. An imported animation is an asset of kind
  `sequence`, not `image`: a still is one picture however long it is on
  screen, and a sequence is a different picture at each moment, so a consumer
  that branches on the kind would otherwise draw N frames as one. Both doors into
  the library MUST classify a name the same way: an entry imported as a still and
  one imported as a sequence, given the same name and tags, MUST answer the same
  `category` and `category_source`. Naming a frame the import EXPECTS TO EXIST MUST
  NOT clamp the index to the last frame: a folder numbered from five with three
  frames asks for 5, 6 and 7, and a clamp there reads the last frame repeatedly and
  then reports a file the person can see as missing.
- **R12** Any randomness is explicit and seeded from scene/source identity;
  otherwise evaluation is deterministic, and the same scene produces the same
  frames byte for byte at the same revision.
- **R13** Rasterisation is the CPU pass into one RGBA layer, which then takes an
  ordinary path: a PNG still for the panel, or the shared encoder for a
  materialised file. A motion scene reaches the compositor only after
  materialisation, as an ordinary video clip.
- **R14** Frame sequences come from a bounded worker pool: one core left to the
  visiting writer, at most 16 threads, at most 192 MiB of finished canvases ahead
  of the writer. Frames reach the writer in index order and are byte-identical to
  a one-thread sweep.
- **R15** Bounds: `MAX_MOTION_SCENE_BYTES` 4 MiB, `MAX_MOTION_NODES` 4096,
  `MAX_MOTION_NODE_DEPTH` 16, `MAX_MOTION_ANIMATIONS` 4096,
  `MAX_MOTION_KEYFRAMES` 4096, `MAX_MOTION_TEXT_BYTES` 64 KiB,
  `MAX_MOTION_CANVAS_PIXELS` 16 384², `MAX_MOTION_FRAMES` 200 000.
- **R16** Materialisation renders persistent generated media, preserves source and
  asset provenance, registers it through the ordinary media commands and inserts
  ordinary clips. A re-render never silently replaces an existing canonical
  `MediaId`, and a timeline-referenced asset is never treated as disposable cache.
- **R17** `materialize` and `publish` require a live app because the CLI ships no
  FFmpeg libraries; `publish` is library save + render + import + insert through
  ordinary validated commands.
- **R18** The four bundled starters validate in CI and are copied into the motion
  library on every use, so an app update ships corrected starter content.

- **R-AIG1** Each project MAY persist project-level AI video generation settings
  (`width`, `height`, exact rational `frame_rate`) in `.orproj`; old projects open
  unchanged with the effective default 1920×1080 at 30/1 fps. The settings are
  independent of sequence export resolution/FPS and preview resolution/FPS, and
  changing one group MUST NOT overwrite another.
- **R-AIG2** Generation MUST apply the target size and rate from the first frame:
  the evaluator scales the scene's resolved geometry directly to the target canvas
  (no high-resolution render followed by downscale), and frame `i` is evaluated at
  the exact rational instant `i / rate` (no 60 fps loop sampled/thinned to 30 fps,
  no update-count dependence). Duration, motion velocity, keyframes and animation
  consistency are preserved across rates. Preset resolutions are 144p, 360p,
  720p, 1080p, 1440p and custom 16–4096 px; preset rates are 24, 25, 30, 48, 50,
  60 and arbitrary bounded rationals; aspect ratio is preserved for landscape,
  portrait and custom sizes.
- **R-AIG3** A generated media item MAY carry `generation` metadata recording its
  kind/source, actual width/height/frame_rate and the settings snapshot used.
  Changing project settings MUST NOT auto-regenerate any asset; the project query
  reports which assets differ (resolution and/or frame rate) and a deliberate
  regenerate is required. A failed render MUST leave the old asset in place, and
  no timeline, media link or keyframe is lost.
- **R-AIG4** When the sequence export frame rate is higher than a generated
  asset's recorded frame rate, the project status and the export surface MUST
  warn that the generated source needs regeneration for motion at the higher
  rate rather than silently repeating frames.

## Data model and invariants

- `MotionScene`, `MotionCanvas`, `MotionNode`, `MotionAnimation`,
  `MotionKeyframe`, `MotionCamera`, `MotionAsset` are the typed document; the
  parser rejects unknown fields rather than ignoring them.
- A scene's duration is exact and finite; every keyframe time lies inside it.
- `scene_id` is a UUIDv4 and identifies the scene, not a project.
- Gradient and corner radius are optional; absent means the earlier look.
- A keyframe's easing is optional and governs the segment that starts at it; absent
  means the animation's easing, which is why a version 5 document is unchanged. The
  last keyframe's easing is read by nothing, because no segment starts there.
- Generated media carries its provenance record
  ([external-tools spec](../external-tools/spec.md) R13–R14).

## Component responsibilities and contracts

- `or_motion` owns parse, validate, inspect and the typed edit operations; it has
  no renderer and no FFmpeg dependency.
- `or_render::motion` owns rasterisation, frame iteration and PNG encoding.
- `or_app_bridge` owns materialisation and the panel's preview call.
- The panel and CLI never mutate a scene by hand; they issue typed operations.

## Errors, cancellation and recovery

- Diagnostics name the offending node and the code (`MOTION_INVALID_EASING_CURVE`,
  `MOTION_INVALID_CORNER_RADIUS`, `MOTION_INVALID_GRADIENT`,
  `MOTION_EDIT_NOT_TEXT`, `MOTION_EDIT_NOT_SHAPE`).
- A cancelled materialisation leaves no half-written media item in the project.
- An existing canonical media item is never replaced by a re-render; the person is
  offered a new item instead.

## Performance and resources

- A 1080p scene rasterises on the CPU inside the render budget; parallel frame
  generation changes wall time only, never bytes (R14).
- Memory is bounded by the in-flight canvas cap (R14) and the canvas-pixel cap
  (R15), so a hostile canvas cannot allocate unbounded memory.
- No measured end-to-end scene throughput is claimed here; measured numbers live
  with the renderer's campaign pages, and the MotionScene-specific cost rows are
  recorded in `docs/reference/quality.md`.

## Cross-platform behaviour

- The CPU rasteriser and the bundled fonts are shared, so a scene renders
  identically on macOS, Linux and Windows.
- Starter validation runs on every host; the materialisation journey is proven on
  macOS and is **UNVERIFIED** end to end on Linux and Windows.
- GPU rasterisation of a scene is not implemented and not claimed.

## Acceptance criteria

- **AC1** Every bundled starter parses and validates.
- **AC2** A scene evaluates deterministically in document order, and an animation
  holds its last value outside its keyframes.
- **AC3** A malformed `easing_curve`, an out-of-range corner radius and an invalid
  gradient are each refused with their specific code.
- **AC4** Evaluation reads no asset and no font, and a remote asset is refused.
- **AC5** A time outside `[0, duration)` is refused rather than clamped.
- **AC6** A scene over any bound in R15, a duplicate node id, nesting past the
  depth limit and an animation naming a missing node are each refused, and an
  invalid scene is never partially drawn.
- **AC7** The same scene produces byte-identical frames for a multi-thread and a
  single-thread sweep.
- **AC8** A materialised clip is an ordinary clip that trims, splits, saves and
  exports.
- **AC9** A re-render does not replace an existing canonical media item.
- **AC10** `or motion materialize` without a live app fails with the reason.

- **AC11** A render whose media item was deleted MUST read as DETACHED, separately from
  STALE and MISSING, and MUST name the media a person has to put back. A project that
  holds the media MUST still read the render by its source alone, and a caller that cannot
  read the project MUST claim nothing about the media — not "detached" and not "current",
  but the answer its source alone supports. `or composition record` MUST refuse an id the
  project does not hold, naming the mistake. The editor MUST draw a detached render beside
  the stale ones with its own glyph and its own sentence, because a clip that left the
  project is invisible on the timeline and would otherwise be invisible here too.

- **AC12** A row in the render panel MUST open the clip its render went into, by the
  media item the link records, resolved against the clips the window holds and handed
  to the timeline as a selection — which is what opening is, since the inspector and the
  viewer follow the selection. A media item no loaded clip holds MUST be reported as a
  clip this view has not loaded yet, in words, rather than doing nothing. A row with no
  handler MUST NOT be drawn as openable.

- **AC13** Two renders whose sources share a file name in different folders MUST be
  drawn differently: the file name on its own line and the folder apart from it, so
  neither is lost to truncation. A source stored as a bare name MUST NOT repeat itself
  as its own folder, and the sentence beside a row MUST name the file rather than the
  whole path.

- **AC14** A scene's image assets MUST be part of what a render recorded. The link
  MUST carry each file the scene names, with the digest it held at render time, read
  relative to the scene's own folder — which is where the renderer reads it. An EDITED
  image MUST make the row stale and the answer MUST name that file, not the scene, or a
  person is sent to edit a file that did not change. A DELETED image MUST make the row
  missing rather than stale: the two ask for different work, and re-rendering a scene
  whose image is gone either fails or silently drops the layer. A dependency path the
  renderer would refuse — absolute, a URL, or one that climbs out with `..` — MUST NOT
  be recorded, because no render read it and watching it would report the row stale
  forever. A scene that does not parse MUST record no dependencies rather than failing
  the write. A ledger written before dependencies existed MUST load and be judged by its
  source alone.
- **AC15** `or composition refresh` MUST render a stale link and leave a current one
  alone. Proven by one lane through the VERB: a current link is refused with a sentence
  saying its source has not moved and writes no file; after the source is edited the row
  reads `stale`, a refresh answers with the rendered id and the output file exists, and
  the row reads `current` again — which is only true if the digest was recomputed rather
  than left as it was. Editing once more MUST go stale again, so the re-record is the
  thing that made it current and not the render alone. A second link into a second clip
  that has not moved MUST be skipped by `--all` with a reason, and its output MUST NOT be
  written; a second sweep MUST answer with no renders and a message. Every one of those
  MUST be reachable from a project that has never been opened by a person.
- **AC16** A STALE row in the render panel MUST offer to render again, and the control
  MUST be absent on every other state and absent rather than inert without a session. A
  render in flight MUST say so and MUST NOT be startable twice, and the panel MUST re-read
  the ledger when it finishes, so a row that settled stops being drawn as needing a
  render. A render that failed MUST leave the row as it was AND MUST say what happened:
  a panel that stops its spinner and leaves the row unchanged is indistinguishable from a
  button that was never wired up, and it is what this panel did until the ledger's own
  refusal sentences were drawn. Every answer a render can give — it wrote a file, it
  declined because there was nothing to do, or it failed — MUST appear beside the row's
  state rather than instead of it, because the state is the ledger's truth about the file
  and the answer is what the button just said. A refusal the build does not recognise
  MUST still be shown, and MUST NOT be reported as a success. The button and the verb MUST
  apply the same rules — the refusal sentences, the path resolution and the dependency
  reading all live in the domain, not in either front end. A refusal code a person can be
  handed MUST read as a sentence naming the next step, from ONE table every surface asks,
  because a code only a panel can receive would otherwise reach the person as engine text
  written for whoever composed the programme.
- **AC19** A keyframe MUST be able to carry its own easing and its own curve, and the
  segment starting at that keyframe MUST use them while the remaining segments keep the
  animation's easing — so an imported animation that mixes an ease-out entrance, a linear
  hold and a bounce exit keeps all three. A malformed keyframe curve MUST be refused with
  `MOTION_INVALID_EASING_CURVE` at the KEYFRAME's path, not the track's, and a version 5
  document MUST parse, validate and re-serialise without growing either key.

- **AC20** A Lottie MUST open as an EDITABLE LAYER, not as a rendered video: its shape
  layers MUST arrive as typed nodes with their own geometry and colour, its animated
  transform MUST arrive as tracks, and the document's own per-segment curves MUST
  survive. A `.lottie` container MUST open through the same entry point as a plain
  document and MUST produce the SAME scene from the same animation. What a scene cannot
  express (a gradient, a trim path, a repeater, a mask, a precomposition, text, an image
  layer, a layer effect) MUST be reported once rather than approximated, and a document
  where everything is dropped MUST be refused with those reasons. The import MUST NOT
  panic on a malformed or truncated container, MUST refuse an oversized container
  before unpacking it, and the same document MUST import to the same scene id.

- **AC17** An SVG document MUST open as EDITABLE GEOMETRY, not as a picture of itself:
  every shape it draws MUST arrive as a path node whose segments are typed numbers, in
  the document's own order, and the scene MUST validate. A document whose shapes all
  needed shading a scene cannot draw (a filter, a gradient fill, a clip, a mask, an
  embedded image, text) MUST be reported rather than silently approximated — the answer
  MUST name what was left behind, and a document with nothing left to draw MUST be
  refused with those reasons rather than imported empty. A malformed document MUST be
  refused with its own code and MUST NOT panic. A document that declares a canvas larger
  than the bound MUST be CLAMPED, and its geometry MUST be scaled with the canvas: a
  clamped canvas holding unclamped coordinates draws its artwork off the frame. The same
  bytes MUST import to the same scene id, and a document hidden with `visibility` MUST
  not be imported — `display="none"` is already gone before the importer sees it, so the
  lane that proves this MUST use the attribute the importer actually reads.

- **AC18** A card released on a lane MUST land at the time under the pointer: measured at
  two positions a quarter and a half of the way along the same lane, the second MUST read
  twice the time, so a constant answer is caught. A release outside every lane MUST
  measure nothing. A landing MUST be sent in `overwrite` mode and an append MUST NOT. A
  position that is not a time MUST produce no time rather than a clip at zero.
- **R24** A motion plate dragged from the library onto the timeline MUST be placed at the
  time the gesture named, not at the end of the track. The release pixel names a moment
  only the timeline panel can measure — it holds the lanes and their scroll offset — so
  the measurement MUST happen there and be carried onward as a typed time rather than
  re-derived downstream. A landing MUST be written in `overwrite` mode, because the
  moment may fall inside an existing clip and the default `insert` refuses an overlap
  outright: a card rejected for landing where it was dropped is a control that
  contradicts the hand. A release that names no lane MUST append rather than invent a
  position, and so MUST a position that is not a time (not finite, negative, absent). The
  seconds-to-time conversion MUST keep the resolution a gesture has — milliseconds — and
  MUST NOT snap to a stored boundary, because that would move a drop the person aimed.
  The two rules — where a landing becomes a time, and which mode a landing requires —
  MUST be one implementation each, shared by the widget, the shell that runs the commands
  and the lanes that prove them.

- **R21** A scene audit MUST check the WHOLE animation rather than a sampled instant:
  `or motion audit --file PATH [--samples N]` walks the duration and reports each
  (node, kind) finding ONCE with the first sample it appeared at, because "the title
  leaves the frame" is not actionable until it says when. Every sample MUST lie strictly
  inside `[0, duration)` — the scene's interval excludes its end, so a sample there is
  refused by the evaluator and every node then reports `draws_nothing` as an artefact of
  the sampler. The single-time `layout` query and the sweep MUST answer from the same
  per-time code, or a finding one reports cannot be reproduced by the other.
  A character no bundled face can draw MUST be reported by the same helper
  `motion validate` and the materialiser use, naming its code points, because
  `.notdef` paints nothing and the gap is otherwise silent.

- **R25** A link's OBSERVED digest MUST be what the folder holds now, not what the link
  recorded. `observed_digest` is the machine-readable answer to "would a render of this
  source produce different bytes", and it used to fold the RECORDED dependency digests
  in — so editing a scene's image left `observed_digest` equal to the recorded digest
  while the row was correctly reported `stale`. Two answers to one question, and the
  one a caller could diff was the wrong one. The digest MUST therefore be computed from
  the bytes read during the same walk that decides which dependencies moved, and a
  dependency that cannot be read MUST fold in as an EMPTY digest rather than as the
  value it used to have, so a deleted file cannot pass for the file it replaced. One
  walk MUST answer both questions: reading every dependency twice for one answer is
  the cost this requirement removes.

- **R26** A link MUST answer "has anything beside this project moved" without reading a
  byte. `CompositionLink::fingerprint` and `CompositionLedger::fingerprint` fold the
  recorded digest, every path, and each file's length and modification time into one
  number; a path that cannot be seen folds in a marker of its own, so a deletion, a
  permission change and a folder that became a file are three different answers. `stat`
  MUST be the whole cost: a caller that re-read every source and every image on a timer
  would read the folder to learn nothing. The fingerprint is NOT the state and MUST NOT
  stand in for one — two pictures of the same length written inside one clock tick share
  it — so it decides only when to ASK, and the state still reads the bytes. A ledger
  that cannot be parsed MUST answer `COMPOSITION_LEDGER_UNREADABLE` rather than a
  number, because a number would be compared against the caller's last one and silently
  agree; a project with no ledger MUST answer the empty ledger's fingerprint instead,
  because every project starts that way.

**R25a — a dependency of a dependency is a dependency.** A code file imports other files,
and an edit three levels down changes the picture while the file the person named is
byte-identical. A link MUST therefore watch what its source NAMES, walked transitively to
`CompositionDependency::MAX_DEPENDENCY_DEPTH` (3) levels and `MAX_DEPENDENCIES` (64) files,
recording each resolved file ONCE by its canonical path so a diamond is one dependency and
a cycle terminates. The walk reads the names a file states — `use`/`mod` for Rust,
`import`/`from` for Python — and resolves the ones that land on a file beside the source;
a name that resolves to nothing (a standard-library module) is LEFT OUT, because no render
read it and watching it would make the row stale forever. A scene's `assets[]` goes through
the same walk, so one rule serves both kinds and neither record path can watch a different
set from the other.

- **R28** A project's relative paths are resolved against the project's OWN folder, whatever
  form the project was named in. `Path::parent()` answers an EMPTY path for a bare file name,
  so a verb that treats it as the folder turns every stored source into a path relative to
  the shell — the same command then answers `current` with an absolute `--project` and
  `missing` (or refuses outright) with a relative one. One helper answers the folder, and it
  resolves the path absolutely first.
- **R28a** A sweep that reports "no watched render has moved on" MUST also name every watched
  render that needs a person rather than another attempt. A watched link in `missing` or
  `detached` is asking for a file or a clip, and answering only about what moved reads as
  "everything is fine" while one of the person's own watched renders is gone (found by running
  `composition refresh --auto` with one watched link whose source had been deleted). The list
  is `CompositionLedger::watched_links_needing_attention`, it names a row by id and state, it
  is carried on EVERY answer of the sweep and not only the empty one, and a caller that cannot
  see the project claims nothing about a clip it cannot see.
- **R28b** A media item holds ONE composition link, and a second render may take that row only
  by naming it. Replacing a row is how a refresh updates its own render, so a re-record of the
  SAME source (and the same output) always replaces, whatever id it arrives under. A DIFFERENT
  source or output against a linked item MUST be refused with the row's id and the source it
  was recorded for, because the two cases need different next steps: re-render the row that
  exists, or say which row is being replaced. Refusing in silence is what this replaces —
  `composition_count` stayed the same while one render's row disappeared, so the count was
  not even a way to notice. A caller that NAMES the row it is replacing is asking for the
  replacement, and MUST be obeyed: the refusal's own sentence points at that path, so a
  refusal that also refused an explicit id would be advice nobody could follow (found by
  doing exactly what the sentence said).
- **R27** A render MUST be able to declare that it keeps itself current, and that
  declaration MUST NOT start anything by itself. `CompositionLink.auto_refresh` is a
  flag in the ledger — absent reads as false, and false MUST write no key, because a
  render that rewrites a file without being asked is a change nobody agreed to. What the
  flag changes is what a surface that is ALREADY looking at the folder does, and exactly
  one such surface RENDERS on it: `or composition refresh --auto`, through
  `CompositionLedger::auto_refresh_candidates`. The window's poll MUST re-read the LIST
  and MUST NOT start a render: a watched row that went stale is drawn as stale and its
  own render control starts the render, because a timer that could begin an encode would
  be a writer nobody is watching. `auto_refresh_candidates` MUST exclude three things —
  a link nobody asked to watch, one whose source is missing, and one whose clip left the
  project. The last two need a person rather than another attempt, and a sweep
  that retried them would fail on every pass for as long as the cause lasted. Candidates
  MUST be ordered by id so two runs over one folder ask in the same order. Re-recording
  a watched link MUST NOT clear the flag: the flag is the person's decision, and
  re-recording is exactly what a refresh does.
- **R22** A stale link MUST be re-renderable on request, through the same materialiser a
  first render goes through, by ONE verb rather than by a person re-recording by hand:
  `or composition refresh --project PATH --attach DESCRIPTOR (--id LINK_ID | --all)`. The
  re-render MUST read the source's CURRENT bytes and MUST recompute both the digest and
  the dependency list from them, because a refresh that rendered and did not re-record
  leaves the row stale forever — a control that appears to work and never settles. A link
  that is NOT stale MUST be refused rather than rendered (`--id`) or accounted for rather
  than rendered (`--all`): the state is the only thing that says whether a re-render is
  what the row needs, and re-rendering a current link writes the same bytes and reports a
  change that did not happen. The refusal MUST say why in terms of the row's own state —
  a current render needs no render, a missing source needs the file found and not a
  re-render, and a DETACHED render needs its clip back, because there is nowhere for a
  fresh render to go. A sweep MUST consider EVERY link rather than only the stale ones,
  so a person can tell "the others are current" from "the others were never looked at",
  and it MUST answer for the links it left alone as well as the ones it rendered. A sweep
  where nothing moved MUST succeed with a message rather than fail, because that is the
  moment a person reaches for it. A failed render MUST leave the ledger untouched: a
  recorded digest after a write that did not happen would report a file current that was
  never written. A path the ledger stores MUST be resolved through the same refusal the
  state is judged with, so a caller acting on a link cannot read a file the ledger itself
  would refuse. The same render MUST be reachable from the row's own panel, so a
  person looking at a stale render does not have to leave the window to act on it. The
  RULES that decide what a render means — which state refuses, how a stored path is
  resolved, and which files beside the source are dependencies — MUST be one
  implementation shared by both, even though the transports differ (the verb asks an
  attached app over IPC; the window calls the engine in process).
- **R19** A rendered composition MUST be able to carry a LINK to what produced it, and
  the link MUST answer whether its source has changed since. The record MUST hold the
  source, the media item it became, the output file, the render parameters and a digest
  over the source bytes AND the parameters — the same code at a different frame rate is
  a different file, so a digest over bytes alone would call it current. The answer MUST
  distinguish STALE (the source changed) from MISSING (the source could not be read),
  because one wants a re-render and the other wants the file found. A relative source
  path MUST NOT climb out of the project folder. The ledger MUST live beside the project
  rather than in it, so a project opens in a build that predates it; a missing ledger is
  empty and a broken one is refused, never replaced. Recording the same MEDIA ITEM twice
  MUST leave one row — keyed on the media item, not on the digest-derived id, because a
  refresh is exactly the case where the id changes. The link MUST also answer whether the
  MEDIA ITEM it rendered into is still in the project: a clip can be deleted while the row
  stays, and a build that reported the render current would be telling a person that a
  clip they can no longer see is up to date. That state MUST be its own — DETACHED, apart
  from STALE — because the two ask for different actions and a re-render is the wrong one
  here: the source is fine and there is nowhere for a fresh render to go. A caller that
  cannot read the project MUST NOT claim any clip is detached, because "the clip is gone"
  and "I could not look" need different answers, and a record naming media the project
  does not hold MUST be refused at the write rather than reported at every read after it.
  The link REPORTS a state whenever it is read; a re-render happens only when a person
  or a script ASKS for one (`R22`), never as a side effect of opening the panel or of a
  read. A link never claims the timeline is showing the new bytes: a render is a file on
  disk, and replacing the media item's source is a separate decision.
- **R20** The link's answer MUST reach a person WITHOUT a terminal. The editor MUST draw
  every render whose source has moved on, naming the source and separating STALE from
  MISSING in something other than colour alone (a glyph and a sentence), and MUST show
  nothing when every render is current — a panel that always reports "fine" stops being
  read, and is not read on the day it matters. A DETACHED render MUST be drawn with them,
  with its own glyph and its own sentence, because it is exactly the case the panel exists
  for: a clip that produced bytes and then left the project is invisible on the timeline
  and would otherwise be invisible here too. The state MUST be computed when the list
  is read, not cached in the ledger, because the only moment it matters is the moment
  after somebody edited the source. A project with no ledger MUST report no renders
  rather than an error, and a ledger that exists but will not parse MUST be refused
  rather than read as empty — reading it as empty hides every render the project has.
  Refresh MUST be absent, not inert, when there is no session. A row MUST be able to
  OPEN the clip its render went into, so a person told that a render's source moved on
  can see the clip it is about without hunting for it: the row carries the MEDIA ITEM
  and the host resolves it to whichever clip currently holds it, because a clip can be
  deleted and re-added while the render is the same render, and two clips can hold the
  same file so an output path would be a guess. Opening MUST be absent rather than
  inert when nothing can be reached, and a clip on a track this view has not loaded
  MUST be reported as that — not as a clip that does not exist and not as a quiet
  no-op, which reads as a broken row. A row MUST name the FILE the render came from
  and, apart from it, the folder — because a long path truncated on one line loses
  the file name a person recognises, and two scenes with the same name in different
  folders would then render as the same string. A stored parentless name MUST NOT be
  followed by a folder line repeating it.
- **R23** An SVG MUST become a scene rather than a bitmap, because the difference is
  whether a person can edit what they imported. The importer MUST keep the DOCUMENT's
  geometry: outlines, their flat colours, their fill rule and their stroke, with curves
  kept as curves. What it MUST NOT do is guess — a filter, a gradient, a clip path, a
  mask, an embedded raster image and text are DROPPED and REPORTED, because an
  approximation nobody asked for is a picture that is wrong in a way the person cannot
  see. Every dropped thing MUST be named once rather than once per shape. The scene MUST
  be bounded: a maximum document size before parsing, a maximum shape count, a maximum
  segment count per path, a maximum canvas edge, and a coordinate bound, so an untrusted
  file cannot ask for unbounded work. A path node MUST carry its geometry in typed
  segments rather than a path string, because a string would need a parser at render
  time and a typed value is what an editor can change; the schema version therefore
  moves to 5, and versions 1–4 MUST keep parsing unchanged. A path MUST refuse a `size`
  instead of ignoring one, since its shape comes from coordinates and a value that
  silently does nothing is worse than a refusal. The renderer MUST flatten curves at a
  FIXED subdivision count, not an adaptive tolerance, because the preview and the export
  must agree on the same scene.

- **R19** A render MUST leave nothing behind. Preview and materialisation create a
  working directory for prepared assets; it MUST be removed on EVERY exit, including
  an early error return, and it MUST be unique per render. The directory used to be
  named from the process and a UUID and removed only on the path that reached the end
  of the function, so every early `?` left one behind — and a person dragging a
  slider renders continuously, which makes this the one place where a leak grows
  while the product is being used. A new scene MUST NOT share a working directory
  with any other: `motion_scene_new` opened a FIXED `or-motion-empty` folder, so two
  requests at once wrote into one directory.

- **R-ONE-KIND-NAME** A motion node kind MUST be written with one name, and that
  name MUST be the one the scene file stores. Measured 2026-12-08:
  `crates/or_motion/src/lib.rs:1051` and
  `crates/or_app_bridge/src/api/motion_library.rs:1127` each held the same seven-arm
  match, while the stored spelling comes from
  `#[serde(rename_all = "snake_case")]` — so a kind added to one copy would have
  been drawn by whatever the other said. `node_kind_name` is now `pub` in
  `or_motion` and the bridge calls it, and a lane serialises every kind and requires
  the hand-written name to match.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_motion/tests/starter_scenes.rs::every_bundled_starter_parses_and_validates` | integration |
| AC2 | `crates/or_motion/src/lib.rs::{evaluation_is_deterministic_and_in_document_order, animation_resolves_by_property_and_holds_outside_its_keyframes, translation_scale_and_geometry_animate_onto_the_instruction, both_new_easings_round_trip_through_scene_json, the_easing_set_is_closed_form_and_bounded, the_overshoot_curves_overshoot_and_settle}` | unit |
| AC3 | `crates/or_motion/src/lib.rs::{a_curve_with_an_x_component_outside_the_unit_range_is_refused, a_curve_solves_its_ends_exactly_and_never_runs_backwards}`; corner-radius and gradient tests in `crates/or_motion/src/edit.rs` | unit |
| AC4 | `crates/or_motion/src/lib.rs::{evaluation_reads_no_asset_and_no_font, a_remote_asset_is_refused_because_rendering_never_fetches}` | unit |
| AC5 | `crates/or_motion/src/lib.rs::{a_time_outside_the_half_open_interval_is_refused_rather_than_clamped, a_keyframe_past_the_duration_is_out_of_range}` | unit |
| AC6 | `crates/or_motion/src/lib.rs::{an_oversized_or_foreign_document_is_refused_before_its_contents_matter, diagnostics_name_the_exact_path_of_every_problem, a_duplicate_node_id_anywhere_in_the_tree_is_refused, nesting_past_the_depth_limit_is_reported_rather_than_recursed_through, an_animation_naming_a_missing_node_or_repeating_a_property_is_refused, an_invalid_scene_is_refused_instead_of_partially_drawn}` | unit |
| AC7 | `crates/or_render/tests/motion_raster_time.rs::motion_raster_time` (thread sweep, distribution of per-frame cost) | integration |
| AC8 | `scripts/ui_scenarios/motion-*.json` journeys; `apps/or_app/test/motion_library_test.dart` (27 tests) | journey + widget |
| AC9 | `crates/or_app_bridge/src/api/motion.rs` materialisation tests | unit |
| AC10 | `crates/or_cli` motion verb tests | integration |
| R19 | `crates/or_core/src/composition_link.rs` (ten lanes: the digest moves with the bytes and with EACH parameter, stale and missing stay apart, a re-record keeps ONE row, a round trip, a hand-edited ledger is refused, a climbing path is refused, a duration comes from its own clock, a source inside the project is stored relative, a malformed link is refused at the door), `crates/or_cli/tests/commands.rs::a_composition_link_reports_a_stale_source_and_a_refresh_keeps_one_row`. **Proven red three ways**: a digest ignoring the render parameters, a staleness test forced to `Current` (`left: Current right: Stale`), and replace-by-id (`composition_count` 1 -> 2) — the last one is why the lane goes through the VERB | unit, cli |
| R21 | `crates/or_cli/tests/commands.rs::a_motion_audit_sweeps_the_animation_and_names_when_a_defect_starts` — a fixture clean at `0/1` that leaves the frame by `1/4 s`; asserts the onset is named, the grid is finer than whole seconds, and one row per (node, kind). **Proven red twice**: a grid collapsed to the duration's ends (`the sweep must find the title leaving the frame`) and dedupe removed (`left: 10 right: 1`), and the glyph report suppressed (`a character no face can draw must be reported`) | cli |
| R20 | `crates/or_app_bridge/src/api/project.rs::composition_view_tests` (five lanes: no ledger is empty, a broken one is refused, a row carries the CURRENT state, editing the source turns it stale with the ledger untouched, a deleted source is missing WITH a reason), `apps/or_app/test/composition_panel_test.dart` (seven lanes: current draws nothing, stale is named, missing is not stale — by glyph as well as word, only the rows that need attention are listed, Refresh absent without a session, Refresh re-asks, a long source name does not overflow). **Proven red twice**: `unwrap_or_else(|_| CompositionLedger::empty())` (`a broken ledger must not read as empty: []`) and `state: "current"` hardcoded (`left: "current" right: "missing"`). A colour-only mutant SURVIVED, and is recorded as decoration rather than signal — the glyph and the sentence carry it | unit, widget |
| R11a | `crates/or_motion/src/lib.rs::sequence_asset_tests` (nine lanes: a pattern needs exactly one conversion and a width, a frame name carries that width, an index past the end holds the last, a time selects the frame its rate implies including a negative time, an empty sequence is refused, one past 600 frames is refused, an unreadable pattern is refused, and a frame index reaches the instruction the rasteriser reads while a still carries none) plus `crates/or_render/tests/motion_sequence.rs` (five lanes: a sequence draws a different picture at each frame time with the file's own value, a time past the end holds the last, a missing frame is a refusal naming the file, an aggregate over 192 megapixels is refused by its own code, and the companions' own 90-frame 720p default fits the bound, and a still carries no index) plus `crates/or_app_bridge/src/api/motion_library.rs::tests::a_scene_with_a_frame_sequence_previews_a_different_picture_per_time` (the preview door stages the folder, decodes the frames and picks one). **Proven red five ways**: the frame selector answering 0 (`Some(0)` vs `Some(2)`), `index_at` answering 0 (two lanes), the staging loop drawing no frames (`frame 0 was staged`), the aggregate bound removed, and every frame file named frame 0 (three lanes) | unit, integration |
| AC11 | `crates/or_core/src/composition_link.rs::{a_render_whose_clip_is_gone_is_detached_rather_than_stale, the_whole_ledger_answers_the_way_one_link_does}` (four cases each: media present, media gone, source ALSO gone so detached wins, and a caller that cannot look so nothing is claimed), `crates/or_app_bridge/src/api/project.rs::composition_view_tests::{a_render_whose_clip_left_the_project_says_so_and_the_others_do_not, a_bridge_that_cannot_look_does_not_claim_a_clip_is_missing, the_bridge_method_asks_the_project_about_its_media}`, `crates/or_cli/tests/commands.rs::a_composition_link_follows_the_media_it_rendered_into` (both halves through the VERB: an id the project lacks is refused at the write with `holds no media item`, and a link whose media is removed reads `detached` from `list` AND from `status`), `apps/or_app/test/composition_panel_test.dart::{a render whose clip is gone is not reported as a changed source, a detached render is counted with the ones that need attention}`. **Proven red five ways**: the media check `if false` (`left: Current / right: Detached`), the lookup treating `None` as an empty set (`left: Detached / right: Missing`, i.e. a build that could not look claiming every clip was gone), `list_compositions` passing `None` — which left the two helper lanes GREEN and is why `the_bridge_method_asks_the_project_about_its_media` exists — the CLI `list` path dropping the media set, and the CLI `status` path doing the same. The panel's COLOUR change survived on its own, which is why the glyph and the sentence are what the lanes assert | unit, cli, widget |
| AC12 | `crates/or_app_bridge/src/api/project.rs::composition_view_tests::a_row_carries_the_media_item_its_render_went_into` (the view names the media item, not the link id and not the output path), `apps/or_app/test/composition_panel_test.dart::{a row opens the clip its render went into, a row that cannot open anything is not drawn as openable}`, `apps/or_app/test/widget_test.dart::{a stale render opens the clip it went into, a row whose clip cannot be found says so instead of nothing}` (through the whole shell: the Levels tool draws the row, the tap selects the clip AND the inspector follows, and an unresolvable media item is said in words). **Proven red four ways**: the row opening the link id instead of the media item (`Expected: ['media-42'] / Actual: ['link-1']`), the panel mounted with no handler (`Found 0 widgets with key [<'timeline-selection-duplicate'>]`), the timeline selecting the clip without announcing it (`Found 0 widgets with key [<'inspector-audio-gain_db'>]` — the first version of the lane only checked the timeline's own marker and stayed green under this mutant, which is why the shell-follow assertion exists), and the unresolvable branch made a quiet no-op (`Found 0 widgets with text containing has not loaded yet`). The not-found RETURN of the timeline's own `selectClipById` is still unproven on its own: every lane reaches the window first, which filters by the same lookup | unit + widget |
| AC13 | `apps/or_app/test/composition_panel_test.dart::{two scenes sharing a name in different folders read apart, a bare file name is not repeated twice in one row}`. **Proven red two ways**: the row drawing the whole stored path again (`Expected: 'intro.scene.json' / Actual: 'scenes/episode-01/shared/intro.scene.json'`), and the folder line drawn for a parentless name (`Expected: exactly one matching candidate / Actual: Found 2 widgets with text "scene.json"` plus the unexpected `composition-folder-link-1`). Truncation is what hid this: the row drew `source` with `TextOverflow.ellipsis`, which cuts from the END — the end being the only part a person recognises | widget |
| AC14 | `crates/or_core/src/composition_link.rs::tests::{an_image_a_scene_reads_is_part_of_what_was_rendered, an_image_a_scene_reads_that_is_gone_asks_for_the_file_not_a_render, a_dependency_path_is_part_of_the_digest, a_ledger_written_before_dependencies_still_reads, a_dependency_list_that_cannot_be_checked_is_refused}` (5 lanes), `crates/or_cli/tests/commands.rs::{a_scene_render_notices_an_image_the_scene_reads, a_scene_asset_that_leaves_the_scene_folder_is_not_watched}`, `crates/or_app_bridge/src/api/project.rs::composition_view_tests::{a_scene_row_counts_its_images_and_names_the_one_that_moved, an_unknown_link_has_no_dependencies_rather_than_an_error}`, `apps/or_app/test/composition_panel_test.dart::{a row says how many files its render read, a stale row names the file that moved, not only the source, a row lists the files it read when somebody asks, a render that reads nothing offers no list to open}`, `apps/or_app/test/widget_test.dart::a scene row names the image that moved, not the scene`. **Proven red six ways**: the judge not consulting the dependencies at all (`left: Current / right: Stale` and `left: Current / right: Missing`), a deleted image called stale (`left: Stale / right: Missing`), the digest folding in a dependency's PATH but not its CONTENT (`left: "717cd0ce15e22fb8" / right: "717cd0ce15e22fb8"` — a mutant that stayed GREEN until the content assertion was written), the dependency caps dropped (`left: Ok(()) / right: Err(InvalidLink)`), the field made mandatory (`an older ledger loads: UnsupportedFormat`), the empty list always written (`...\"dependencies\":[]`), the CLI collecting no dependencies (`\"dependencies\":0` where 1 was expected), the CLI's `..` guard removed (`\"dependencies\":1` where 0 was expected), the row's count hardcoded (`left: 0 / right: 1`), the view never reporting a change (`the second answer says WHICH file moved`), and the row's sentence naming the source again (`Expected: 'Stale — images/logo.png changed since this was rendered' / Actual: 'Stale — title.ormotion.json changed since this was rendered'`). Two mutants stayed green and are recorded rather than papered over: dropping `skip_serializing_if` on the dependency list on its own (nothing asserted the omission until the assertion was added to `a_dependency_path_is_part_of_the_digest`), and recording the count but never reading a dependency's content | unit + CLI + widget |
| AC16 | `crates/or_app_bridge/src/api/project.rs::composition_view_tests::{a_render_that_needs_nothing_is_refused_in_the_rows_own_words, a_render_whose_clip_left_asks_for_the_clip_rather_than_rendering, a_caller_that_cannot_look_is_not_told_the_clip_is_gone, an_unknown_link_cannot_be_refreshed}`, `apps/or_app/test/composition_panel_test.dart::{a stale row offers to render again, and asks once, a row that needs no render does not offer one, a render in flight says so and cannot be started twice, a render that failed leaves the row saying what it said, a refused render says what the engine said, a render with nothing to do says so on the row}`, `apps/or_app/test/widget_test.dart::a stale render can be rendered again from its row` (through the shell: the Levels tool draws the row, the tap reaches the gateway, and the row SETTLES). **Proven red four ways**: the state check removed so a current link is rendered (`an answer: MOTION_INVALID_JSON`), the button offered on every state (`a missing row must not offer a render`), the button left enabled while rendering (`Expected: null / Actual: <Closure: () => Future<void>>`), the mount supplying no handler (`Found 0 widgets with key [<'composition-render-link-renderable'>]`), and the shell skipping the re-read (`a render that was recorded must stop being drawn as needing one`). **Proven red again five ways for the answer line**: the answer dropped on success (`a render with nothing to do says so on the row`), the engine text shown instead of the sentence (`the engine text must not be the sentence the row shows`), `COMPOSITION_RENDER_FAILED` removed from the table (`The render did not finish`), all seven new composition and asset sentences removed (`COMPOSITION_NOT_FOUND must have a sentence of its own, not the engine's`), and the catch-all branch deleted (`an unrecognised failure must still reach the person who pressed it`). A redundant guard inside the row's own `_render` was REMOVED after a sabotage of it stayed green: the button's `_rendering` disable is the mechanism, and the lane asserts that rather than the guard | unit + widget |
| R19 | `crates/or_app_bridge/src/api/motion_library.rs` (`TransientDirectory`, whose `Drop` is the whole claim; it is exercised by every preview and materialise lane in that module, and the `or_scratch` crate's own `a_scratch_directory_exists_and_then_does_not` pins the mechanism) | unit |
| AC20 | `crates/or_motion/src/lottie.rs::{a_shape_becomes_a_node_a_person_can_edit, an_animated_transform_becomes_tracks_with_its_own_curves, a_scale_keyframe_animation_is_read_as_a_multiplier, the_animation_draws_differently_at_its_two_ends, a_gradient_and_a_trim_path_are_reported_rather_than_invented, a_hold_keyframe_steps_instead_of_gliding, a_lottie_that_is_not_one_is_refused_with_its_own_code, an_oversized_document_is_refused_before_it_is_parsed, the_same_document_imports_to_the_same_scene_id, a_dotlottie_container_opens_through_the_same_door_as_a_plain_document, a_deflated_container_is_unpacked, a_container_without_an_animation_says_so, a_file_that_is_neither_a_document_nor_a_container_is_refused_by_its_own_door, a_truncated_container_is_refused_rather_than_walked_off_the_end}`, `crates/or_cli/tests/semantic_cli.rs::{motion_from_lottie_writes_a_scene_of_editable_shapes_and_tracks, motion_from_lottie_reports_what_it_could_not_keep, motion_from_lottie_refuses_a_file_that_is_not_one, motion_from_lottie_refuses_a_duration_that_is_not_a_duration}`, `crates/or_app_bridge/src/api/motion_library.rs::tests::{opening_a_lottie_gives_an_editable_scene_with_its_tracks, opening_a_dotlottie_container_gives_the_same_scene}` | unit + integration |
| AC19 | `crates/or_motion/src/lib.rs::{a_keyframe_easing_governs_only_the_segment_that_starts_at_it, a_keyframe_curve_that_is_not_a_function_of_time_is_refused_by_its_own_path, a_version_five_scene_still_parses_and_does_not_grow_a_keyframe_easing_key}`. **Proven red twice**: `sample_animation` reading the animation's curve instead of the keyframe's (the mixed-easing fixture's first segment comes back linear), and the per-keyframe curve check removed (a curve with `x2 = 1.4` validates) | unit |
| AC17 | `crates/or_motion/src/svg.rs::{a_drawing_becomes_geometry_a_person_can_edit, a_document_that_asks_for_a_filter_says_what_it_left_behind, a_gradient_fill_is_reported_rather_than_invented, a_document_whose_shapes_all_needed_shading_says_which_shading, a_shape_the_document_hides_is_not_imported, a_broken_document_is_refused_with_a_reason, a_document_with_nothing_to_draw_is_refused_rather_than_imported_empty, a_huge_canvas_is_clamped_and_its_geometry_scaled_with_it, an_oversized_document_is_refused_before_it_is_parsed, the_same_document_imports_to_the_same_scene_id}`, `crates/or_render/src/motion_path.rs::{a_closed_path_is_filled_and_not_only_outlined, an_open_path_is_not_filled, even_odd_cancels_an_overlap_that_nonzero_keeps, a_stroke_draws_its_outline_where_nothing_is_filled, a_shape_with_no_fill_and_no_stroke_draws_nothing, a_curve_is_drawn_between_its_endpoints_rather_than_as_one_line, a_path_moves_with_the_node_position, a_path_rotation_turns_its_ink_about_its_own_centre, the_same_path_renders_identically_twice}`, `crates/or_cli/tests/semantic_cli.rs::{motion_from_svg_writes_a_scene_of_editable_geometry, motion_from_svg_reports_what_it_could_not_keep, motion_from_svg_refuses_a_file_that_is_not_a_drawing, motion_from_svg_refuses_a_duration_that_is_not_a_duration}`, `crates/or_app_bridge/src/api/motion_library.rs::tests::{opening_an_svg_gives_an_editable_scene_rather_than_a_picture, opening_a_broken_drawing_answers_with_its_own_code, opening_a_scene_file_still_takes_the_json_route}`, `apps/or_app/test/motion_library_test.dart::an imported drawing is listed and named as a drawing`. **Proven red** twenty ways: the canvas clamp dropped (the `20000x10000` fixture imports unclamped), the geometry scale dropped (`and it must be scaled with the canvas`), a filter note dropped (the dropped list comes back empty), a gradient reported as black (an invented colour instead of a report), `visibility` guard deleted (`the second shape was imported`), the fill skipped (four pixel lanes), `even_odd` treated as `nonzero` (`[255,0,0,255]` where the overlap must cancel), every contour treated as closed (`an open path must enclose nothing`), `CURVE_SUBDIVISIONS` set to 1 (the arc's apex goes blank), the node position dropped, the stroke skipped, the start-segment validator rule dropped, the coordinate bound dropped, a size allowed on a path, geometry allowed on a non-path, `resolve_node` dropping the path, the SVG routed to the JSON reader, the `path` kind named `image`, the validator box anchored on the node position instead of the geometry, and the CLI's dropped list emptied | unit + integration + widget |
| AC18 | `apps/or_app/test/widget_test.dart::a dropped motion card lands where it was released` (two positions on the same lane measure two times, so a constant answer is caught; a release outside every lane measures nothing), `apps/or_app/test/timeline_drop_test.dart::{a landing is placed in overwrite, an append is not, a landing time keeps the resolution a gesture has, a position that is not a time does not become one}`. **Proven red twice**: `motionDropSecondsAt` returning a constant instead of the pixel (`Actual: <NaN>` from the two-position ratio), and `insertModeForDrop` returning null for a landing (`a landing is placed in overwrite`). A third mutant that dropped the finite/negative guards also failed (`a position that is not a time does not become one`). **A first version of this lane passed with a deliberate mutant, which is how the duplicated measurement was found**: `motionDropSecondsAt` and `_motionDropAt` implemented the same arithmetic twice, so the mutant edited one copy and the lane measured the other; the drop now calls the accessor | widget + unit |
| R22 | `crates/or_cli/tests/semantic_cli.rs::motion_publish_refreshes_a_render_whose_source_moved`, `crates/or_core/src/composition_link.rs::tests::a_link_hands_out_resolved_paths_and_refuses_the_same_ones`. **Proven red three ways**: the refresh rendering without re-recording (`a refreshed link must be current again: {"state":"stale"}` / `left: String("stale") right: String("current")`), the state check removed so a current render is rendered again (`refreshing a current render must be refused`), the sweep collecting only the stale links (`the link that did not move must be accounted for rather than rendered` / `left: Some(0) right: Some(1)`), and the resolver bypassed (`and it must name a path that cannot exist, not one a read would succeed on`). A fifth attempt — `root.join(&link.source)` at the call site — did not compile at all, the fields being private, which is the reason the resolvers exist rather than being a defect found by a lane | cli + unit |
| R25 | `crates/or_core/src/composition_link.rs::tests::a_dependency_is_read_once_for_both_its_state_and_its_digest` — a current link (nothing moved, both ways of asking agree), an edited image (one read already answers both, and `observed_digest` MOVES where it used to stay equal to the record), a deleted one (the digest slot is empty, not the recorded value) and the state the ledger then reports. **Proven red** by folding the recorded digests back in: `the single walk saw exactly what a second walk would see` fails together with the `observed_digest` assertion | unit |
| R26 | `crates/or_core/src/composition_link.rs::tests::a_fingerprint_notices_every_change_a_watcher_must_see` — the same folder twice answers the same number, then a dependency list that gained an entry, an edited image, an edited source, a deleted image and a re-recorded link each move it. `crates/or_app_bridge/src/api/project.rs::composition_view_tests::the_fingerprint_moves_only_when_a_file_beside_the_project_does` — the bridge's answer over a real folder, including a same-length rewrite and the difference between a MISSING ledger (the empty ledger, not an error) and a DAMAGED one (`COMPOSITION_LEDGER_UNREADABLE`). `apps/or_app/test/composition_watch_test.dart` — a folder that did not move is not read again, one that moved is, a ledger that stays unreadable keeps being asked, a reload that changes the folder settles in one extra read, starting twice is one watch, and a list somebody else read can be recorded without a read. **Proven red**: dropping the recorded digest from the fold (`re-recording a link against unchanged files is a change a watcher must see`), ignoring the modification time (`an edited image changes the fingerprint`), compressing `null` to "unchanged" in the watch (`Expected: <3> / Actual: <0>`), and recording the pre-reload fingerprint (`Expected: <1> / Actual: <3>`) | unit + widget |
| R25a | `crates/or_core/src/composition_link.rs::tests::{a_dependency_of_a_dependency_is_watched, an_import_graph_records_each_file_once_and_survives_a_cycle, an_import_that_names_no_local_file_is_left_out}` — a file two imports deep is read at render time and its edit moves the digest; a diamond records each file once and a three-file cycle terminates; `import os` watches nothing because it lands on no local file. **Proven red** by stopping the walk at depth 0 (`watched: ["render.py"]`) | unit |
| R27 | `crates/or_core/src/composition_link.rs::tests::a_watch_reaches_a_render_whose_source_moved_and_nothing_else` — four links into one folder: only the watched, stale, reachable one is a candidate; the same ledger with the clip removed answers NONE, because a detached render needs its clip back rather than another render. `crates/or_core/src/composition_link.rs::tests::a_ledger_written_before_a_watch_existed_reads_as_unwatched` — an older file reads as false and an unwatched link writes no key, while a watched one round-trips. `crates/or_cli/tests/commands.rs::a_watched_composition_says_so_and_only_it_is_swept` — through the verb: the default is false, `--watch` takes, a plain re-record does NOT clear it, both flags at once is refused, `watch` lists the row with its state, and `watch --off` empties the list. `apps/or_app/test/widget_test.dart` — the bell writes through the gateway and the row says so afterwards. **Proven red**: dropping the watch filter (two candidates where one was expected), dropping the stale filter (three candidates where one was expected), clearing the flag on a re-record (`a re-record must not silently stop watching a render`), and unwiring the row's bell (`Found 0 widgets with key [composition-watch-link-watchable]`) | unit + CLI + widget |
| R28 | `crates/or_cli/tests/commands.rs::a_project_named_by_a_bare_file_name_still_finds_what_hangs_off_it` (status and dependencies with the project named relatively), `crates/or_cli/src/commands.rs::project_root_tests` (the platform behaviour itself; **proven red** by dropping `std::path::absolute`) | unit + integration |
| R28 | `crates/or_core/src/composition_link.rs::tests::a_second_source_cannot_take_a_media_items_row_without_saying_so` (three cases in one lane: a different source is REFUSED and the refusal names the row and its source; naming the row replaces it; a re-record of the same source replaces whatever the id). **Proven red** by disabling the check — the lane panicked `a second source is refused: ()`. The behaviour was found by running the verbs: a scene's row disappeared while `composition_count` stayed at 2 | unit |
| R28a | `crates/or_core/src/composition_link.rs::tests::a_watch_reaches_a_render_whose_source_moved_and_nothing_else` (the candidate list AND the attention list, with the media visible and blind; **proven red** by adding `Stale` to the attention filter — `left: [("aaa", Stale), ("ccc", Missing)]`) | unit |
| R28a | `crates/or_core/src/composition_link.rs::tests::a_second_source_cannot_take_a_media_items_row_without_saying_so` | unit |
| R28b | `crates/or_core/src/composition_link.rs::tests::a_second_source_cannot_take_a_media_items_row_without_saying_so` | unit |
| R23 | `crates/or_motion/src/lib.rs::{a_path_with_drawn_geometry_is_valid, a_path_node_without_geometry_is_refused, a_path_that_starts_without_a_move_is_refused, a_path_coordinate_outside_the_bound_is_refused, a_path_holding_too_many_segments_is_refused, a_size_on_a_path_is_refused_because_it_would_be_ignored, geometry_on_a_non_path_node_is_refused, a_paths_bounds_include_its_control_points, an_empty_path_has_no_bounds, a_version_four_scene_still_parses_and_validates}`, `crates/or_motion/src/edit.rs::{a_paths_editor_box_sits_on_its_own_geometry, a_path_offers_an_outline_but_not_a_resize_handle}`. Limits: `MAX_MOTION_PATH_SEGMENTS` 4096, `MAX_MOTION_PATH_COORDINATE` 100000, `MAX_SVG_BYTES` 4 MiB, `MAX_SVG_CANVAS_EDGE` 8192. Schema 5; versions 1–4 parse unchanged | unit |
| AC15 | `crates/or_cli/tests/semantic_cli.rs::motion_publish_refreshes_a_render_whose_source_moved` (one lane through the whole verb: refusal before, render, `current` after, stale again after a second edit, the sweep's skip with its reason, and the empty sweep's message). **Proven red four ways**: not re-recording (`left: String("stale") right: String("current")`), rendering a current link (`refreshing a current render must be refused`), sweeping only the stale links (`left: Some(0) right: Some(1)`), and no message on an empty sweep (`and it says so: {"refreshed":[],"skipped":[…]}`) | cli |
| R-AIG1..4 | `crates/or_core/src/application/tests/ai_generation.rs::{ai_generation_settings_round_trip_through_command_query_history_and_file, a_never_configured_project_reports_the_legacy_defaults_without_writing_a_key, generated_media_records_its_actual_shape_and_identifies_what_became_outdated, a_matching_generated_asset_is_current_and_export_needs_no_warning, two_projects_keep_independent_ai_generation_settings}`, `crates/or_core/src/ai_generation.rs::tests::{presets_keep_landscape_and_portrait_shapes, an_asset_names_the_settings_that_moved}`, `crates/or_render/tests/motion_target_canvas.rs::{a_scene_draws_directly_at_its_target_canvas_instead_of_downscaling, thirty_fps_renders_thirty_exact_instants_and_matches_sixty_fps_at_even_frames, a_rational_rate_is_evaluated_at_exact_frame_times}` | unit, integration |
| R-ONE-KIND-NAME | `crates/or_motion/src/lib.rs::tests::every_node_kind_is_reported_the_way_it_is_stored` — every kind serialises to the string `node_kind_name` answers, and the seven names are distinct. **Proven red** by shortening one arm: `left: "rect" / right: "rectangle"` | Rust unit |

Recorded test gaps: no per-version golden-frame comparison is automated beyond
parse-and-validate; byte-identity across thread counts is asserted by the raster
cost test's own comparison but not re-asserted through materialisation on all
three hosts; no Linux or Windows materialisation journey is recorded.

## Non-goals and rejected alternatives

- Live `MotionClip` in the timeline without a separate schema/architecture gate;
  WebMotion; Remotion or Motion Canvas as runtimes; generative motion providers.
- GPU rasterisation of a scene.
- Rejected: accepting an unimplemented primitive and rendering nothing (it would
  make a scene lie); executing any code or expression from a scene; resolving
  fonts from the system or the network.
- A Lottie is imported as a SNAPSHOT, not linked: editing the `.json` afterwards
  does not change the scene. Scene-to-Lottie export does not exist and is not
  implied — a scene has no precomposition, matte or trim path, so the round trip
  would be lossy in the direction nobody can report.
- `dotlottie-rs` and its `thorvg` rasteriser are refused (ADR 0020): a player is a
  second renderer for a product that has one. The container is read; the picture is
  drawn by `or_render::motion` like every other scene.

## Open decisions

- **Per-version golden frames.** v1 to v4 are asserted to parse and render
  identically by unit tests, but no golden frame per version exists. Whether
  byte-exact goldens are stable enough across hosts to commit is undecided; a
  perceptual threshold would be the alternative.
- **Materialisation byte identity.** The raster pool is byte-identical to a
  one-thread sweep in the cost test, but that identity is not re-asserted through
  materialisation on all three hosts.
- **Cross-platform journeys.** Linux and Windows materialisation is UNVERIFIED.
- **Live scene clips.** Whether the timeline should ever hold a scene clip instead
  of materialised video is deferred to a separate architecture decision.

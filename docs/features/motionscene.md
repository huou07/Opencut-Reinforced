# Feature — MotionScene (Deterministic Code-to-Video)

Last reviewed: 2026-12-22

Scope: turning source code into a short, deterministic illustration that can be
previewed, materialised, inserted into an ordinary timeline and exported.

## Contract (ADR 0007)

MotionScene is a versioned, **declarative, non-executable** data format
(`.ormotion.json`). It has no script, shader, HTTP, environment, glob, shell,
provider or hidden font lookup, and evaluation makes **zero** model calls.

Envelope: `format`, `schema_version` (4; a version 1, 2 or 3 document still
parses and renders identically), UUIDv4 `scene_id`, `name`, exact `duration`,
`canvas`, typed `assets`, `nodes`, `animations`, and an optional `camera`.

- Time is nonnegative finite `RationalTime` on a half-open `[0, duration)` local
  timeline with exact-time random access.
- Primitives: `Group`, `Text`, `Rectangle`, `Ellipse`, `Arrow`, `Image`. ADR
  0007's `Polyline` is absent from V1 rather than accepted and ignored, so a
  renderer-gated kind can never render as an empty node.
- Animation: typed translation, scale, rotation, opacity, bounded geometry, and
  supported fill/stroke values with a small named easing set plus an optional
  custom curve (`easing_curve`, schema version 4, ADR 0014): a CSS-style cubic
  Bézier `[p1x, p1y, p2x, p2y]` whose x components must stay in `0..=1`. A
  malformed curve is refused with `MOTION_INVALID_EASING_CURVE`. When the field
  is absent the named `easing` applies, so old scenes are unchanged. The named
  set is `linear`, `ease_in`, `ease_out`, `ease_in_out`, `ease_out_back` and
  `ease_out_bounce`; the last two were added so a composition and a clip
  keyframe (which already offered `ease_out_back`/`ease_out_bounce`) can express
  the same motion. Both are closed-form, so evaluation stays deterministic and
  the overshoot never needs a simulation step.
- Camera: optional `camera.keyframes` with `pan_x`, `pan_y`, `zoom` (0.25–4) and
  `rotation_degrees`, interpolated with the same easing set (and its own
  optional `easing_curve`) and applied to every
  resolved instruction. Absent camera means identity, so old scenes render
  unchanged; assets may carry the camera body too.
- Charts and diagrams start as typed templates over those primitives.
- Any randomness must be explicit and seeded from scene/source identity; V1 is
  otherwise deterministic.
- Text uses the shared `cosmic-text` bundled-font path — not a second text engine.
  By default ASCII lines use Inter and a line containing non-ASCII (Vietnamese)
  uses Be Vietnam Pro, so stacked marks get the display face.
- A text node may set its own typography (schema version 2, ADR 0012): `font`,
  `font_weight`, `text_align`, `line_height` (a multiple of the type size) and
  `letter_spacing` (points). Absent fields mean the version 1 behaviour, so old
  documents render unchanged. Only the two bundled OFL faces exist; a scene cannot
  name a font it does not ship.
- `size` on a text node is an explicit box: its width caps the measured line, its
  height bounds the block, and the block anchors at the box's top. Alignment is
  meaningful only inside a box. Without a box a line is measured against the
  canvas and shrunk (down to 60 % of the requested size) or wrapped before it is
  rasterised, so a long Vietnamese title cannot run off the frame.
- Typography is edited through typed operations — `set_font_family`,
  `set_font_weight`, `set_text_align`, `set_line_height`,
  `set_letter_spacing` — so a scene is never mutated by hand, and a shape is
  refused with `MOTION_EDIT_NOT_TEXT`.
- A rectangle may set `corner_radius` (canvas pixels, clamped to half the shorter
  side when drawn) and any shape may set a two-stop `gradient`
  (`{from, to, angle_degrees}`) that replaces its flat `fill` across the node's
  own box (schema version 3, ADR 0013). Absent fields keep the square, flat look
  of earlier versions. Out-of-range values are refused with
  `MOTION_INVALID_CORNER_RADIUS` or `MOTION_INVALID_GRADIENT`, and
  `set_corner_radius` is the typed operation the inspector uses; a non-shape is
  refused with `MOTION_EDIT_NOT_SHAPE`. A gradient is authored in the scene file
  or by the agent, not by a picker in the inspector yet.
- Image nodes draw a decoded PNG asset resolved relative to the scene file, with a
  16 MiB encoded / 64 megapixel bound; a missing image keeps the visible
  placeholder.

## Canonical path

```
MotionScene → parse → validate → evaluate exact time → RGBA layer
            (CPU rasteriser) → PNG still (panel preview)
                             → shared encode path (materialisation/export)
```

Rasterisation is the `or_render::motion` CPU pass: the scene's vector
instructions are painted into one RGBA layer, which then takes an ordinary path —
a PNG still for the Motion panel, or the shared encoder for a materialised file.
ADR 0007's `or_render/wgpu` step is the compositor that carries decoded media and
timeline overlays; a motion scene reaches it only after materialisation, as an
ordinary video clip. Rasterising scenes on the GPU is a separate, measured change,
not something the current path claims.

A frame sequence is produced by a bounded worker pool rather than one thread per
sequence: one core is left to the visiting writer, the pool is capped at sixteen
threads so a wide host can fill more than an eight-core budget, and the finished
canvases waiting ahead of the writer are bounded at
192 MiB, so a long scene is limited by the encoder rather than by memory. Frames
still reach the writer in index order and are byte-identical to a one-thread
sweep; parallelising only changes wall time.

Preview and materialisation share the evaluator. The materialisation-first rule
means: render persistent generated media, preserve source/asset provenance,
register it through normal media commands, and use ordinary timeline clips. A
re-render never silently replaces an existing canonical `MediaId`, and a
timeline-referenced materialised asset is not cache-only.

## Project AI video generation settings

Every project carries its own AI-generated video settings in `.orproj`
(`ai_generation`: width, height, exact rational frame rate), kept separate from
the sequence export canvas/rate and from preview. The project settings panel and
the illustration/materialize surfaces edit resolution presets (144p, 360p, 720p,
1080p, 1440p or custom 16–4096), frame rate presets (24, 25, 30, 48, 50, 60 or a
rational such as 30000/1001), and preserve the project's orientation/aspect.
The CLI exposes the same values with `or project ai-generation` and
`or project set-ai-generation`; `or motion materialize`, `motion publish` and
`motion asset insert` default to them when flags are omitted.

The target canvas and rate take effect during generation: the scene evaluator
scales resolved geometry directly to the target canvas before rasterization
(never rendering large and downscaling), and evaluates frame `i` at the exact
rational instant `i / rate` — a 30 fps project renders one frame per instant in
a 30 fps timeline, not every other frame of a 60 fps loop. Generated media items
that are added by the dialog, the Motion panel or the CLI publish/insert paths
carry `generation` metadata (actual size, rate and settings snapshot). Changing
the project settings never rewrites existing assets: the status query names
assets whose recorded size or rate differs, and regeneration is an explicit
action (re-render / composition refresh, which writes atomically and keeps the
old file on failure). When the sequence frame rate is above a generated asset's
recorded rate, the status query and the export dialog warn that the source needs
regenerating for true motion at that rate.

## Producers and surfaces

- Authored in the app's Motion panel (compose, edit and insert a rendered clip). A
  composed draft is editable on the canvas — move, text, colour, size, add and
  delete — through the typed operation set in `or_motion::edit`; see
  [motion-assets.md](motion-assets.md#editing-a-composed-scene).
- A scene authored outside the app can be opened in the same canvas: **open a
  scene file** reads one `.ormotion.json`, validates it and adopts its images
  into the app library (`motion_scene_read`). A scene saved with **Save to
  library** reopens from its row (`motion_scene_from_asset`), so the canvas is
  not limited to the session that composed a scene. Both paths return the same
  scene JSON and node boxes as composition, so every edit and the materialiser
  treat them identically.
- External agents and templates are first-class producers. CLI verbs are
  `or motion validate`, `inspect`, `evaluate`, `layout`, `render`, `from-code`,
  `materialize` and `publish`; `materialize` and `publish` need a live app
  because the CLI ships no FFmpeg libraries. `publish` also saves the scene to
  the motion library, imports the render and inserts the clip, so the agent's
  default path is the CLI.
- Four starter compositions ship inside the app bundle. Opening one copies its
  document into the motion library root and opens it through the ordinary
  `motion_scene_read` path, so a starter is editable, saveable and renderable
  exactly like a scene the user composed; see [Bundled starters](#bundled-starters).
- Materialised output appears in the library and on the timeline like any media.

## Bundled starters

`apps/or_app/assets/motion_starters/` carries four scene documents — a title
card, a name bar, an end card and a quote card. They are ordinary
`.ormotion.json` files: the same schema, the same validator and the same
renderer as an authored scene, so the content cannot drift from the contract.
`or motion validate --file <path>` accepts each one, and
`crates/or_motion/tests/starter_scenes.rs` keeps them valid as the schema moves.

The Motion panel lists them above the empty canvas
(`motion-starter-<id>`). Choosing one copies the document to
`<motion library root>/starters/<id>.ormotion.json` and opens it as the draft;
the copy is rewritten on every use, so an app update ships corrected content
instead of leaving a stale scene behind. From there the flow is the normal one:
edit the draft, **Add to timeline** materialises it, and the on-timeline row
offers **Render again**.

Four compositions are the shapes a first project most often needs, not a
gallery: the library, not the bundle, is where user content lives. A template
that wanted a composition used to be text overlays only; a starter is the
materialised scene that fills that gap without a second asset pipeline.

## A render that remembers what it went into

Not an image — a link. A materialised render is an ordinary media item on the
timeline, and `compositions.json` beside the project keeps one row per render:
the source, its kind, the media item it went into, the output file, the render
parameters and a digest over both. The state is computed on every read, never
cached, because the only moment it matters is the moment after somebody edited
the source.

Four answers, and they are four because they ask for four different actions:

| State | Means | What to do |
|---|---|---|
| `current` | the source still hashes to what was rendered | nothing |
| `stale` | the source moved on | render again |
| `missing` | the source cannot be read | find the file, or re-record |
| `detached` | the render is fine, the clip it went into is gone | put the clip back, or remove the row |

`detached` is deliberately not a flavour of `stale`: re-rendering a detached
link would produce a fresh file with nowhere to land, because the media item the
project was told about no longer exists. Detached wins over stale — a person
whose clip is gone can see that before they fix the source.

A caller that cannot read the project claims nothing about the media, so a
build without the project says whatever the source alone supports rather than
reporting every row as detached. The write side is where this is enforced:
`or composition record` refuses an id the project does not hold rather than
writing a row that could never read as current.

The editor draws detached rows beside the stale ones — in the Levels panel with
the other renders that need attention, with their own glyph (`link_off`) and
their own sentence, because a colour change alone is not a signal somebody
reliably reads.

## What a render read, not only what it ran

A scene can name images, and the renderer reads each one from the scene's own folder.
That makes the images INPUTS to the render even though they are not the scene: replacing
a logo changes the picture without changing one byte of the scene file.

The ledger used to digest the scene alone, so that edit was invisible — the row kept
saying *current* about a render that no longer matched. That is the worst kind of wrong
answer, because it is a confident one. A link now carries every file the scene named,
with the digest each held when the render ran, and the digest folds them in by path as
well as content.

| The answer | What happened | What a person does |
|---|---|---|
| *current* | every file matches what the render recorded | nothing |
| *stale*, naming the file | an image was edited | render again |
| *missing*, naming the file | an image was deleted | put the file back |

The two failure answers are separate because they ask for different work. Re-rendering a
scene whose image is gone either fails or quietly drops the layer, so offering a render
button for a file that is not there would be an answer nobody can act on.

The panel says how many files a render reads, and lists them — which moved and which did
not — only when somebody asks, because stating every dependency of every link on open
would read the whole folder each time the panel is drawn. A path the renderer itself
refuses (absolute, a remote URL, or one that climbs out of the scene's folder with `..`)
is not recorded: no render read it, and watching it would keep the row stale forever.

**Not claimed:** a dependency is a file the *scene* names. A code artefact that imports
another module still has no graph — the renderer executes text, and nothing walks what
that text names.

## Opening the clip a row is about

A row is a report about a clip, so the row opens that clip: tapping it selects the
clip the render went into, and the inspector and viewer follow the selection.

The row carries the MEDIA ITEM the link records, not the link's own id and not
the output path. A clip can be deleted and re-added while the render is the same
render, so a link id would be a stale handle; and two clips can hold the same
file, so an output path would be a guess at which one is meant. The window
resolves the media id against the clips it holds and hands the timeline a
selection — selecting IS opening, because the panes already follow the selection.

A media item no loaded clip holds is the honest case of a clip on a track whose
page has not been loaded, which is what a long timeline looks like before it is
scrolled. That is said in words ("on a track this view has not loaded yet")
rather than swallowed: a quiet no-op reads as a broken row. A row with no handler
is not drawn as openable at all, for the same reason.

A row names the file, and the folder apart from it. The one line it used to draw
was the whole stored path with an ellipsis, and an ellipsis cuts from the END: a
long path lost exactly the file name a person recognises, and two scenes called
`intro.scene.json` in different episodes rendered as the same string. The name now
has its own line with the folder under it, and a source stored as a bare name is
not followed by a folder line repeating it.

**Not claimed:** the row does not re-render on its own, does not watch the
filesystem, and does not open the clip on a track whose page has not been loaded —
it says so and asks the person to scroll.

## Asking a render to happen again

`or composition refresh --project PATH --attach DESCRIPTOR (--id LINK_ID | --all)`
re-renders a link whose source has moved, through the same materialiser a first
render goes through.

The verb is the whole difference between a report and a fix. A row could already
say "stale"; nothing could act on it without recording the link again by hand,
which is a person doing bookkeeping to recover from a file edit.

| The row says | `--id` | `--all` |
|---|---|---|
| `current` | refused: its source has not moved, so a render would write the same file again | skipped, with that sentence as the reason |
| `stale` | re-rendered, and re-recorded, so the row reads `current` afterwards | re-rendered, and re-recorded |
| `missing` | refused: restore the file, then refresh | skipped, naming the cause |
| `detached` | refused: bring the clip back first | skipped, naming the cause |

A render answers in three ways, and only one of them changes the row: it wrote a
file, it declined because there was nothing to do, or it failed. The panel draws
that answer as its own line beside the state, because the state is what the ledger
says about the file and the answer is what the button just said. Until it did, a
refusal and a success looked identical from the outside — the spinner stopped and
the row went on saying what it said, which is what a button that was never wired
up looks like too.

A refusal the build does not recognise is still shown, worded as a failure. The
one thing that must never happen is a press that produces nothing on screen and
nothing in the log.

Two details decide whether the verb is usable:

- **The re-record is the point.** A refresh that rendered but did not write the
  new digest leaves the row stale forever — a control that looks like it works and
  never settles. The digest AND the dependency list are recomputed from the bytes
  that were just read.
- **A sweep accounts for what it left alone.** `--all` walks every link, not only
  the stale ones, so "the others are current" is an answer rather than an absence.
  A sweep where nothing moved succeeds with a message, because that is exactly the
  moment somebody reaches for it.

A failed render leaves the ledger untouched: a recorded digest after a write that
did not happen would report a file current that was never written.

### The same verb, where the row is

A stale row draws a play button. It drives the same materialiser the verb does, and
the two share every rule that decides what a render means: which state refuses,
which paths are resolved and how, and which files beside the source count. They do
not share the transport — the verb asks an attached app over `or_ipc`, the button
calls the engine in process — so the rules live in `or_core` and each side carries
its own request. A rule copied into the button instead would be the second
implementation this arrangement exists to avoid.

The button is drawn only on a **stale** row, and only when a session exists:

- a `current` row needs no render, and pressing a button that writes the same bytes
  again teaches people the button does not work;
- a `missing` row needs its file found and a `detached` row needs its clip back —
  neither is a render, and a render in either case fails or lands nowhere;
- absent rather than inert without a session, the rule Refresh already follows.

While a render runs the row says "Rendering again…" and the button is disabled, which
is the whole once-only guarantee: a second tap would queue a second job for the same
file. When it finishes the list is **re-read**, because whether the row settled is the
LEDGER's answer and not the button's — a render can succeed and the source move on
again in the same second. A render that failed leaves the row saying what it said; the
engine's own message is where the reason lives.

**Not claimed:** the button has no progress bar or cancel — a long render is one
spinner and one disabled control, and the job surface that would carry a percentage
is the export path's, not this one. Nothing runs a refresh on a timer, and nothing
watches the filesystem for the edit that made the row stale.

## A drawing that stays a drawing

Importing a logo used to make a picture of it. The media importer has no SVG
decoder in the shipped FFmpeg profile, so a `.svg` was rasterised to a PNG at the
door and arrived on the timeline as an ordinary image — correct for a mark that
sits on a card, useless for one somebody wants to change.

The Motion panel's **Open a scene file** control now takes a `.svg` as well, and
what it returns is geometry: every shape in the document becomes a `path` node
whose segments are typed numbers, so moving a point, recolouring a shape or
changing its outline is an edit rather than a re-export. `or motion from-svg
--source logo.svg --output logo.ormotion.json` writes the same scene from a
script.

| The document says | The scene gets |
|---|---|
| an outline, straight or curved | `path` segments: `move_to`, `line_to`, `quad_to`, `cubic_to`, `close` — curves stay curves |
| a flat fill, a flat stroke | the same colour, the same width |
| `fill-rule: evenodd` | `even_odd`; anything else is `nonzero` |
| a filter, a gradient, a clip, a mask, an embedded image, text | nothing — and the answer names it once |
| a canvas larger than 8192 px | a clamped canvas with the geometry scaled to match |

Nothing is approximated. A gradient does not become its first stop and a filter
is not silently skipped: a shape that needed either is left out and reported, and
a document where every shape needed one is refused with the reasons instead of
being imported empty. What comes back validates, renders through the ordinary
rasteriser and materialises through the ordinary encoder, so an imported drawing
is a scene like any other.

**Where a person meets it.** The Motion panel's file control accepts `.ormotion.json`
and `.svg`; an imported drawing appears in the object list labelled **Drawing**
with its shapes as paths, carries an outline control, and has no resize handle —
its size is its coordinates, and the validator refuses a `size` on a path rather
than ignoring one.

**Not claimed:** there is no SVG EXPORT and no round trip back to `.svg`; a
gradient, pattern, clip path or piece of text is reported, never reconstructed;
SMIL or scripted SVG animation is not read (a scene animates from its own
keyframes); and the MEDIA importer still rasterises a `.svg`, because a clip on
the timeline is a picture of the artwork while this path is about the editable
drawing.

## Bounds

Code and its highlight theme are untrusted input: bound the parser, never execute
the sample, and bound asset size, node count, duration and evaluation work.

An imported SVG is untrusted input too: refused past 4 MiB before parsing, bounded
to 4096 shapes, 4096 segments per path and coordinates within ±100 000, with the
canvas clamped to 8192 px.

## Deferred

Live `MotionClip` in the timeline without a separate schema/architecture gate,
WebMotion (isolated browser sidecar for HTML/CSS/Canvas/WebGL), Remotion/Motion
Canvas as runtimes, and generative motion providers.

A reusable, parameterised motion asset format and app-level library are
implemented as [ADR 0010](../adr/0010-motion-assets-and-reusable-library.md)
phases 1–2: the document, typed parameters, classifier, store, `or motion asset`
verbs, the Motion panel (browse, edit, compose, drag and drop) and the
`motion_asset_list` / `motion_asset_insert` MCP tools all exist. A placed clip
still becomes materialised video, not a live scene reference, because the
timeline has no scene clip type: that remains the deferred part.

## Where

- `crates/or_app_bridge/src/api/motion.rs` — bridge surface
- `crates/or_core/src/composition_link.rs` — the ledger of what produced each render, the files each one read, the four states it answers, and the resolved paths a caller acts on
- `crates/or_cli/src/commands.rs::run_composition_refresh` — the one verb that turns a stale row back into a render
- `crates/or_motion/src/svg.rs` — an SVG document into scene geometry, and what it left behind
- `crates/or_render/src/motion_path.rs` — a path node drawn: scanline fill with its fill rule, then its stroke
- `crates/or_render/` — evaluation into the render spine
- `apps/or_app/lib/` — Motion panel and insertion flow
- ADR: [docs/adr/0007-declarative-motion-scenes-and-procedural-isolation.md](../adr/0007-declarative-motion-scenes-and-procedural-isolation.md),
  [docs/adr/0012-scene-typography-schema-v2.md](../adr/0012-scene-typography-schema-v2.md),
  [docs/adr/0013-scene-shape-style-schema-v3.md](../adr/0013-scene-shape-style-schema-v3.md),
  [docs/adr/0017-a-vector-path-node-and-schema-version-5.md](../adr/0017-a-vector-path-node-and-schema-version-5.md)

## Related

- [motion-assets.md](motion-assets.md) — the reusable asset document, classifier and library
- [text-captions.md](text-captions.md) — shared text path
- [export.md](export.md) — exporting the combined edit
- [../specs/features/motionscene/spec.md](../specs/features/motionscene/spec.md) — the normative contract this document describes

# Feature — Timeline Editing

Last reviewed: 2026-12-19

Scope: the editing core — tracks, clips, exact-time operations, selection,
snapping, undo, and the interaction surface that drives them.

## Model

One Rust-owned timeline with closed track kinds (Video, Audio, Text, Caption)
and closed clip content (Media, Text, Caption, Compound). Stable clip IDs, exact
rational start/duration, and lossless media source ranges are canonical. Text and
caption clips have no fake media IDs or ranges. A compound clip names a sequence
instead of a source: it draws that sequence's picture and sound. Nesting is refused
when a clip names a sequence the project does not hold or when one sequence draws
itself (directly or through other compound clips); a held sequence also may not
carry its own master or buses, because its sound is flattened into the programme
that draws it. Selection, viewport and drag previews are
presentation-only.

## Commands

Every operation below is a validated command on the shared path and produces one
`ChangeSet`, one history entry and one revision increment.

| Area | Commands |
|---|---|
| Tracks | add video/audio track, remove empty track, track enabled/locked/solo |
| Clips | insert, move (same or cross track), trim edge, split, ripple delete, delete, duplicate |
| Grouping | multi-clip group move as one command (one undo) |
| Time | speed/playback rate (1/16×–16×), reverse, freeze frame |
| Audio | clip volume and mute |
| Markers | add, move, rename, delete; marker-aware snapping |
| History | undo, redo, transactional groups |

Every row is reachable from the `or` CLI (`timeline ...`, `media ...`), including
the group move (`timeline move-clips`), playback rate, reverse and freeze
(`timeline set-clip-playback`), the sequence canvas (`timeline set-canvas`) and
its shutter (`timeline set-shutter`),
so an agent edit and an inspector edit share one validated path.

The re-cut verbs each name the reason they cannot run, instead of falling through
to "operation arguments are invalid": `timeline slide-clip` answers
`TIMELINE_SLIDE_NEEDS_BOTH_NEIGHBOURS` when the clip is at either end of its track,
`TIMELINE_SLIDE_NEIGHBOURS_MUST_TOUCH` when a neighbour does not share the edge the
slide would borrow from, and `TIMELINE_SLIDE_WOULD_EMPTY_NEIGHBOUR` when the amount
asked for would consume one — three different fixes that one code named none of
(2026-12-13). The app's sentence table answers all three.

Time is exact and half-open. A split takes an exact interior point and Rust
generates the right-clip ID. **Reverse is picture-only:** a reversed clip plays
silent, because the mixer walks a decoded window forward and a backwards picture
cannot carry a forward soundtrack. The clip
keeps its audio, so playing it forwards again restores the sound; the inspector,
the context menu, the palette and the shortcut all state the consequence and ask
before applying it when the clip's media carries an audio stream (owner decision
2026-11-15, spec AC13). Ripple delete shifts only later clips on the same
track. Trim uses an absolute timeline edge. Freeze is one boolean on media
content that keeps the real `source_range`, so unfreezing restores footage and
trim/split behave normally; preview maps every offset to `source_start`.

## Interaction contract

- Pointer: click/select, drag to move, drag clip edges to trim, drag empty lane
  space to pan the timeline viewport in both axes, ruler scrub, playhead drag,
  clip context menu (including advanced trim/slip/roll/move dialogs). Right-click
  selects the clip it acts on, so the menu and the inspector describe the clip
  that was pointed at. Panning never changes zoom, snapping or clip selection.
- Keyboard: shortcuts resolve through one shell `Shortcuts`/`Actions` map and
  never fire while a text field holds focus. Blade tool toggles with C/V.
- Every gesture dispatches one command; no optimistic edit geometry is applied
  from Flutter.
- Snapping uses the canonical marker-aware Snap query with revision and
  project-instance guards; a snap shows visible ruler feedback before dispatch.
- Pages are bounded (at most 100 clips per track page) with explicit "load more".

## Linked clips

A link group is a set of clips that move and trim together — the ordinary case is
a picture and the sound that came with it. The group id lives on the clips, so a
clip is in at most one group.

- Dragging one member dispatches ONE command for the whole group, so one undo puts
  the picture and its sound back together.
- The strip draws a bracket around the union of a group's spans, across tracks,
  keyed `timeline-link-join-<id>`. A group with only one member loaded draws none:
  that is paging, not a pairing.
- Relinking a clip that is already in a group MOVES it and clears the group it
  left in the same change. Before that, the abandoned member named a group of one
  — a project the file reader refuses, written by the command that wrote it.
- Unlinking clears every member, not only the clips named, for the same reason.
- A ripple trim of a member is refused with `TIMELINE_LINKED_RIPPLE_UNSUPPORTED`
  rather than approximated: closing the gap would shift clips the person did not
  select.
- There is deliberately no per-kind rule. Two picture clips or two sound clips
  link as well as a pair, and a restriction the model cannot state would refuse a
  pairing the engine holds.

## Nested sequences (compound clips)

A compound clip is one block on the timeline that draws another sequence. It is
not a flattened copy: editing the inner sequence changes every compound clip that
names it, and the project validator refuses a project whose clips name a sequence
that does not exist or whose nesting revisits a sequence
(`crates/or_core/src/project_document.rs:37`, `:89`, `:190`, `:208`).

- Command: `timeline.insert_compound` with a target track, a sequence and an
  exact-time start and duration (`or timeline insert-compound`).
- Reaching it: right-click a compound clip and choose **Show sequence contents**,
  double-tap it, or select it and press **Sequence contents** in the selection strip
  (`apps/or_app/lib/screens/editor_timeline_panel.dart`, key
  `timeline-selection-contents`; panel in
  `apps/or_app/lib/screens/sequence_contents_panel.dart`). The panel lists what the
  sequence holds and offers removing a sequence a shot no longer needs; the drill-in
  is a read of `_openSequence`, so editing commands during a drill-in target the
  sequence rather than the root timeline.
- Preview and export draw a compound clip through the same compositor as any other
  layer (`crates/or_app_bridge/src/preview.rs:2409`).

The GUI path is pinned by `apps/or_app/test/widget_test.dart:6495` (reached through
the clip's own menu, not by calling the panel) and
`apps/or_app/test/timeline_sequence_view_test.dart`.

## Speed ramps

The inspector's **Speed ramp…** action builds a stepped ramp out of four equal
pieces: it splits the clip at quarter points, assigns each piece the rate along
the chosen start/end speed, stages the pieces while their lengths change, moves
following clips on the same track to make or close room, and packs the pieces
into one contiguous run. Every split, move and rate update is an ordinary
undoable command; a copy of the clip keeps the keyframes the core's recut rules
carry to each piece. Preview and export need no special path because each piece
is a normal clip with its own exact playback rate.

## Live 3D scene clips and beat markers

A 3D scene is project data, not a baked video. `crates/or_core/src/scene3d.rs`
defines the bounded `or.scene3d/1` document (camera keyframes with OR easing,
sun/environment lighting, typed objects, model references) and
`MediaSourceRef::Scene3d` stores it as a media item; a timeline clip on a video
track references that media id. Editing the stored scene changes every clip that
uses it and preview/export re-render the live scene — the scene document is the
source, and no external render is required. `or 3d` authors/validates scenes,
renders preview frames and adds/updates scene media; the same schema is saved and
reopened by desktop app UI and served web UI. The document supports perspective
or orthographic cameras with eased keyframes, a typed object hierarchy
(`children`, `role`, `visible`, single-axis `repeat`) and a full PBR material
(alpha opaque/mask/blend, double-sided, unlit, base-colour/ORM/normal/emissive
texture paths, emissive strength, normal and UV scale). Objects are built from
built-in assemblies, `SceneGeometry` parametric definitions (`box` with bevel,
`sphere`, `cylinder`, `cone`, `torus`, `capsule`, `lathe`, `extrude` with
bevel, `loft`, `sweep`, `mesh`, `repeat`, `transform`, `boolean`
union/difference/intersection and `subdivide`) or imported model files; no fixed
object catalogue bounds what can be described. Geometry is repaired before
upload (invalid indices, degenerate triangles, non-finite attributes and
normals), automatic box-projected UVs fill meshes without UVs, tangents are
generated when missing, and concave extrude bevels fall back safely when an
offset profile would self-intersect. `or 3d` exposes structured verbs
(`object-list|add|update|remove`, `material-set`, `camera-set`, `shot-add`,
`shot-list`, `preview-sheet`, `review`, `import`, `inspect-model`,
`render-views`, `manifest-validate`, `diff`, `validate`, `inspect`, `preview`,
`add|update`) so an assistant can query, direct and review a complete scene
without reading the whole document. A scene can carry a natural-language `brief`
and an ordered `shots` plan (title, purpose, timing, focus ids and named camera
movement). `or 3d shot-add` expands a cinematic camera move (static/wide,
tracking, dolly, orbit, crane, pan, tilt, close-up) relative to an animated
subject into ordinary camera keyframes and preserves cut ordering; world-space
subject poses, projection and camera metrics live in `or_core::scene3d_direction`.
`or 3d preview-sheet` renders labelled per-shot storyboard frames and a contact
sheet through the real renderer; `or 3d review` renders preview frames and
reports measurable quality/continuity evidence — preview luminance/contrast,
declared-focus framing/coverage, shot coverage gaps, per-object motion teleports
and cut continuity (focus jumps, sun/ambient/exposure jumps, camera cut deltas)
plus optional component-manifest validation. It returns structured `ok`/issues
with per-shot camera, environment and framing metrics for iteration rather than
treating a successful render as quality proof. `or 3d manifest-validate` validates a
data-driven `or.component-manifest/1` document against measured per-object
bounds, hierarchy, counts and effective materials; requirements can be required
or aesthetic, matched by id/role/kind/geometry, checked for parent/ancestor
relations, size/ratio/span/separation-like bounds and material properties. The
manifest schema is subject-agnostic (car wheels, character limbs, building parts
use the same rules), and `or 3d diff --before --after` reports added, removed,
reparented and field-level object changes plus scene/camera/environment deltas.
The same structured workflow is implemented in the shared Rust core so GUI, web
and CLI stay on one validated path.

Model import is native and reports its own gaps: glTF/GLB keeps node hierarchy,
matrix/TRS transforms, TRS and morph-weight animation, real linear-blend skinning
(joint hierarchy + inverse bind matrices), morph targets, sparse accessors,
two UV sets, tangents, `KHR_texture_transform`, PBR materials, external/data
textures, base-colour/ORM/normal/emissive/occlusion maps, alpha modes,
double-sided flags, vertex colours and triangle/strip/fan/points/lines
primitives; OBJ keeps geometry, MTL materials, textures, smoothing groups and
`l`/`p` line/point primitives; STL keeps triangle geometry; PLY keeps geometry,
vertex colours and point clouds (drawn as markers). FBX imports through an
optional Blender converter (`OR_BLENDER` or Blender on PATH; Blender is started
with `--factory-startup --disable-autoexec`, converted GLB is cached, and the
source file is kept), and USDA/USDZ uses the built-in text importer for
Xform/Mesh/Scope/Material/UsdPreviewSurface scenes (mesh transforms, points,
face indices, UVs/normals, diffuse/normal/emissive textures, opacity). Binary
USDC crates, compressed/binary-crate USDZ layers, USD variants/time samples,
subset/skin animation, Draco/meshopt compression and Alembic files whose Blender
build lacks the Alembic importer are refused with explicit messages or
warnings; missing models, buffers, textures or unsupported extensions surface
in `inspect-model`/`validate` rather than being silently dropped.
`prepare_scene_for_project` and `or 3d import` copy models with their
dependencies and rewrite URIs to safe project-relative paths; the authoring
bundle packages nested models, OBJ material libraries and scene material
textures. The timeline's **3D** tool opens the native scene panel on desktop and
served web: the **Native 3D** tab keeps the sunset starter controls, and the
**Scene** tab edits the live document directly — hierarchy selection/add/child/
duplicate/delete/group, transform, geometry parameters (plus JSON for advanced
geometry), visibility, semantic role, model path, PBR material including alpha,
double-sided, unlit, emissive and texture paths, source/licence metadata,
environment, camera projection/FOV/keyframes and multi-angle real previews.
Locally pasted `or.scene3d/1` documents are editable, Assistant-created objects
are selectable, and structural validation reports errors/warnings before add;
**Preview** renders a host PNG, **Add scene** inserts the media and a clip at
the end of the first unlocked video track, and **Update scene** rewrites the
media so every linked clip re-renders. `apps/or_app/test/three_d_native_panel_test.dart`
pins both the starter and document-editor flows. Models are relative paths
copied beside the project; project schema 18 carries the source kind, schema 19
carries per-clip background removal and schema 21 carries the portable authoring
bundle. The wgpu renderer consumes sRGB base-colour/emissive textures and linear
ORM/normal/occlusion maps, uses inverse-transpose normals (non-uniform and
mirrored scales), alpha mask/blend pipelines, a bounds-fitted shadow frustum and
a single shared target path for preview, desktop, web and export. The same
render path supports GPU instancing for repeated geometry/material groups,
frustum culling in the camera and shadow light frustums, distance LOD for
parametric meshes, shared identity/instance vertex layouts, cached GPU meshes
and targets, and exposes `Scene3dOptions` plus per-frame draw/cull/instance/
primitive statistics so optimisations can be benchmarked and image-parity
tested without altering visible pixels.

`or timeline detect-beats --media <id>` analyses a clip's audio on the host
(Beat This! model by default, BananaV low-flux comparison optional) and adds
ordinary timeline markers labelled Beat N / downbeat. Markers are editable like
any other marker (add, move, rename, delete) and `timeline.snap` resolves clip
moves, trims and transitions against timeline zero, other clip edges and markers
within its 250 ms tolerance. When Snap is enabled, scrubbing the ruler or lane
playhead snaps to the nearest marker with the same 250 ms tolerance and shows
the marker feedback, so Split at playhead cuts on a beat; the behaviour lives in
the shared Flutter timeline on desktop and served web alike.

## Deferred

Effect-parameter keyframes (transform and opacity keyframes ship; see
[effects-audio.md](effects-audio.md)), arbitrary time-remapped speed curves
beyond stepped pieces, multicam, adjustment layers. Do not add these without an
approved scope and typed migration rules.

## Where

- `crates/or_core/src/` — timeline domain, commands, history
- `crates/or_app_bridge/src/api/` — typed bridge DTOs
- `apps/or_app/lib/` — timeline widgets, inspector, palette, menus

## Related

- [workspace-ui.md](workspace-ui.md) — where these controls live
- [specs/features/editing/spec.md](../specs/features/editing/spec.md) — the normative contract this document describes
- [preview-playback.md](preview-playback.md) — playback of the result
- [architecture/control-plane.md](../architecture/control-plane.md)

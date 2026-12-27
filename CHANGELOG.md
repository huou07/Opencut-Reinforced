# Changelog

## 2026-12-27 — 0.1.33 Linux x86_64 release

- `MachineProfile` detect-once contract in `or_platform` + Linux x86_64 planner in
  `or_os_adapter_deb_x86`: CPU topology/hybrid P-E detection, GPU/DRM discovery,
  render adapter policy, per-codec/bit-depth encode lanes, thread budgets,
  distro/session/portal/Flatpak facts and explicit env overrides
  (`OR_RENDER_GPU`, `OR_ENCODE_DEVICE`, `OR_DISABLE_HW_ENCODE=1`,
  `OR_PROFILE_DEBUG=1`).
- Export probe table and capability cached once per process; export reads the
  frozen thread budgets and keeps one runtime fallback (`OR_ENCODE_FALLBACK`);
  H.264 8-bit 1080p30 parity: 21.388 s / 84.2 fps / 50,424,370 B.
- Web Settings **This machine** reads `GET /api/machine/profile` with one
  session cache and no `dart:io`, fixing `Unsupported operation: _Namespace`;
  unavailable FFmpeg software lanes (for example `libsvtav1`) show unavailable
  instead of a ready lane.
- Portable 100% synthetic `fixtures/ci-smoke-1s/` project and zero-compile CI
  install/smoke lanes for `.deb` and `.flatpak`.


All notable changes to Opencut Reinforced are recorded here.

This project is **pre-MVP**. There are no stable releases. Developer Preview
packages (`dev-<sha>`) are debug builds produced from `main`, expire after a
short window, and are not production installers. Nothing below is a stability
or compatibility promise.

## 2026-12-23 — 3D quality, performance, semantic validation and scene editor

### Added

- **Cinematic scene authoring workflow.** `or.scene3d/1` now carries an optional
  natural-language `brief` and ordered `shots` plan (title, purpose, timing,
  focus objects, named camera movement). New `or 3d shot-add` expands relative
  camera directions (wide/static, tracking, dolly, orbit, crane, pan, tilt,
  close-up) around animated subjects into ordinary camera keyframes while
  preserving cuts; `or 3d shot-list` reports the plan, coverage and cut jumps.
  `or 3d preview-sheet` renders per-shot storyboard frames with a labelled
  contact sheet, and `or 3d review` renders previews and reports structured
  quality/continuity evidence — preview luminance/contrast/clipping, focus
  framing/coverage, shot coverage gaps, object teleports, cut object/lighting
  jumps, camera cut deltas and optional component-manifest validation — with
  `ok`/issues and per-shot metrics. World-pose, projection and camera-metric
  helpers live in `or_core::scene3d_direction`; the Assistant workspace adds a
  `cinematic-scene.md` guide covering brief → asset sourcing → composition/
  animation → shot/camera direction → preview/review iteration → portable
  project/export.
- **glTF completion.** Linear-blend skinning with joint hierarchy and inverse
  bind matrices, morph targets with animated weights, sparse accessors,
  TEXCOORD_1, explicit/generated tangents with vertex TBN normal mapping,
  `KHR_texture_transform`, multi-UV texture slots and point/line primitives
  rendered through dedicated line/point pipelines.
- **Format support and converter boundary.** FBX import through the optional
  Blender converter (`OR_BLENDER`/PATH, `--factory-startup --disable-autoexec`,
  cached GLB, source preserved); built-in text USDA/USDZ importer for
  Xform/Mesh/Scope/Material/UsdPreviewSurface scenes (multiple meshes,
  transforms, UV/normals, diffuse/normal/emissive textures, opacity); explicit
  errors for binary USDC, compressed/USDC-only USDZ and missing Blender
  Alembic/USD operators. OBJ now imports smoothing groups, normals per group
  and `l`/`p` line/point primitives. Model dependency copying scans converted
  format texture references.
- **Geometry authoring.** `SceneGeometry::Boolean` (union/difference/
  intersection via polygon BSP CSG), `Transform`, `Subdivide` (Loop subdivision
  with position welding), automatic box-projected UVs, tangent generation,
  safe fallback for self-intersecting concave bevel profiles, mesh audit and
  repair (invalid indices, degenerate triangles, non-finite attributes, unused
  vertex compaction), and `Group` objects.
- **Semantic Assistant workflow.** Per-object `role` tags, the
  `or.component-manifest/1` schema and `or 3d manifest-validate` validator
  checking required/aesthetic parts, counts, parent/ancestor relations, measured
  size/center/ratio/span bounds and material/texture properties with structured
  issues; `or 3d diff --before --after` compares object/hierarchy/scene state.
- **Renderer performance.** GPU instancing for repeated/grouped parametric
  geometry, frustum culling in both camera and shadow light frustums, distance
  LOD for parametric meshes, `Scene3dOptions` toggles, per-frame draw/cull/
  instance/primitive statistics, shared identity instance layout and
  updated benchmark lane (720p/1080p/stress, p50/p95/p99, CPU/RSS/GPU, parity
  diffs).
- **Scene editor UI.** The 3D panel's **Scene** tab edits live
  `or.scene3d/1` documents: hierarchy selection, add/add-child/duplicate/delete/
  group, transform, geometry parameters plus JSON, visibility, role, model path,
  PBR material/alpha/double-sided/unlit/emissive/textures, source metadata,
  environment, camera projection/FOV/keyframes, multi-angle previews, local
  structural validation and JSON load/refresh. Assistant-created objects can be
  selected and edited without regenerating the scene.
- **App bridge packaging.** Adding/updating a scene from the app now prepares
  dependencies with the same portable core path as the CLI, so model files are
  copied/validated and relative paths stay portable.

### Fixed

- glTF nodes no longer lose skinning, morph targets, weights, sparse overrides,
  secondary UVs, tangents or texture UV transforms; node transforms cancel
  correctly for skinned meshes.
- Skinning/morph/sparse/point-line unsupported warnings replaced by real
  implementations; only genuinely unsupported features (Draco/meshopt, >4 skin
  influences, TEXCOORD_2+) warn.
- Subdivision no longer shrinks closed shapes due to duplicated primitive
  vertices; audit topology is measured by welded positions.
- Renderer stats/bounds account for instances and line/point primitives.

### Limits

- Binary USDC, compressed USDZ, USD variants/time samples/time-sampled animation
  and non-PreviewSurface USD shading are not converted; Alembic and FBX require
  a Blender build with the corresponding importer. Draco/meshopt, >4 skin
  influences, TEXCOORD_2+, GPGPU batching beyond instancing and automatic LOD
  for imported meshes remain future work. Flutter UI code was not executed on
  this host because the Flutter SDK is unavailable here.

## 2026-12-23 — 3D authoring, model interoperability and renderer fixes

### Added

- **Parametric 3D authoring.** `or.scene3d/1` objects now carry parametric
  `SceneGeometry` (bevelled box, sphere, cylinder, cone, torus, capsule, lathe,
  extrude with bevel, loft, sweep, direct indexed mesh, repeat), full PBR
  `SceneMaterial` (alpha opaque/mask/blend, double-sided, unlit, emissive,
  base-colour/ORM/normal/emissive textures, normal and UV scale), `children`
  hierarchy, `visible`, linear `repeat`, orthographic cameras and asset
  provenance metadata.
- **Model interoperability.** Native importers for glTF/GLB (hierarchy, node
  matrix/TRS, TRS animation, PBR materials, external/data textures, alpha,
  double-sided, vertex colour, strip/fan), OBJ/MTL, STL and PLY (faces, vertex
  colour and point-cloud markers); import from local path, URL or the user
  asset library with dependency copying and URI rewriting.
- **Assistant workflow verbs.** `or 3d object-list|add|update|remove`,
  `material-set`, `camera-set`, `import`, `inspect-model` and `render-views`
  with structured JSON, geometry stats, dependency diagnostics and multi-angle
  real previews. Agent workspace guide, CLI help and authoring bundle updated.
- **Geometry and scene tools.** Shared parametric construction, smooth
  normals/UVs, screen-space normal mapping, sRGB/linear texture split,
  bounds-fitted shadows, a reusable geometry stats/bounds API and benchmark and
  showcase lanes.

### Fixed

- **Inverted winding and flat normals** on sphere, cylinder, cone and car glass
  geometry; the cylinder/cone normal-midpoint bug that inverted half of every
  ring is gone (verified by signed-volume and normal tests).
- **Non-uniform and mirrored scale normals** now use the inverse transpose, and
  mirrored meshes keep outward winding.
- **glTF import was silently lossy.** Node `matrix`, external image URIs,
  data URIs, primitive strip/fan modes, vertex colour, emissive colour/strength,
  normal/emissive/occlusion textures, `alphaMode`, `doubleSided` and TRS
  animation now load; previously the red-hue "recolor" heuristic corrupted
  materials and was removed. Missing textures, buffers, models, nodes and
  unsupported extensions (Draco, skinning bind-pose, morph targets, TEXCOORD_1,
  sparse accessors) are reported instead of dropped quietly.
- **Animated models were cached at one time**; scene caching now treats models
  with animation as time-dependent and renders distinct frames.
- **Portable projects drop model dependencies** (glTF buffers/images, OBJ
  MTL/textures, nested model objects and scene material textures); they are now
  copied, rewritten and packaged in the authoring bundle, and missing
  dependencies refuse import rather than passing silently.
- **3D preview colour pipeline** now uploads base-colour/emissive as sRGB and
  ORM/normal/occlusion as linear, with alpha blending/masking and double-sided
  pipelines.

### Limits

- Skinning is rendered in bind pose; morph targets, Draco/meshopt compression,
  morph-weight animation, unsupported glTF extensions, OBJ smoothing groups and
  secondary UV sets are not supported and are reported as warnings. URL import
  needs `curl` on the host. Debug-build benchmark numbers on this host are
  recorded in the session report (integrated Intel UHD 770, Vulkan).

## 2026-12-20 — Web UI parity and canonical OR branding

### Changed

- **The native web client draws the Flutter shell.** The desktop editor uses a
  tool-tab strip in the 264/320 px tool panel instead of a second icon rail, a
  single timeline toolbar, and the Flutter side-panel widths. Below 980 px it
  uses a 52 px vertical tool dock and 82%-height bottom sheets; below 760 px the
  menu bar and tab strip fold into the top bar and a project-switcher sheet, and
  non-editor pages carry a 60 px bottom navigation. Home is a dashboard again.
- **Canonical OR branding.** Every web, PWA, Apple touch, Linux, macOS, Windows,
  Android and Flatpak icon is generated from `assets/branding/OR-logo.png` by
  `scripts/generate_brand_icons.py`; the web title, manifest, boot screen and
  About dialog say OR.

### Fixed

- **Timeline labels no longer collide.** Marker labels are drawn only where
  their measured width fits; marker and trim hit areas follow the touch minimum.
- **Files upload survives a page re-render.** The upload queue is kept in page
  state and draws into the live queue, so a finished media import no longer
  leaves “No uploads yet” beside a file the host already received.

## 2026-12-19 — Native 3D scenes, alpha matting and beat markers

### Added

- **Live 3D scene clips.** `or.scene3d/1` scene documents are project media
  sources (schema 18) rendered natively by OR's wgpu renderer: PBR shading,
  sunset sky/fog, shadow map, camera/object keyframes, road/scenery presets and
  relative glTF/GLB models. `or 3d scaffold|validate|preview|add|update`, the 3D
  panel, and desktop/web hosts share the same source; timeline clips re-render
  live when the scene changes.
- **Model-assisted background removal.** A per-clip `background_removal` setting
  (schema 19) runs verified host models (`u2netp`, `isnet-general`) through the
  shared ONNX Runtime and an edge-aware alpha-matte pass with colour
  decontamination and frame cache. Existing chroma key stays separate; preview
  and export share the same matte path.
- **Beat detection and markers.** `or_audio::beats` adds Beat This! small0 (MIT,
  model store installed) as the default detector and an attributed BananaV
  low-flux comparison; `or timeline detect-beats` adds editable markers via CLI,
  desktop and web.
- **Motion-compensated temporal matte refinement and content-keyed cache.**
  Background removal now warps neighbouring source-frame cutouts through a
  coarse multi-block motion estimate and blends alpha and edge colour only where
  mapped source luma and alpha agree, so stills and holds skip neighbour
  inference, disocclusions keep the current frame and static frames do not
  change. The matte cache is a 160 MiB LRU keyed by source URI, decoded-frame
  content fingerprint, size, model/edge settings and the installed model file
  stamp; replacing a file or reinstalling/removing a model invalidates it, and
  preview/export remain deterministic regardless of seek order.
- **Beat-aligned playhead snapping and cuts.** With Snap enabled, scrubbing the
  shared desktop/web ruler or lane playhead snaps to the nearest marker within
  the same 250 ms tolerance `timeline.snap` uses for clip moves, trims and
  transitions, and shows marker feedback; Split at playhead can therefore cut
  exactly on a beat while marker edits remain ordinary undoable commands.
- **Native 3D panel editing controls.** The 3D tool's native scene panel exposes
  model file, object position/rotation/scale, metallic/roughness, motion speed,
  sun height/intensity, ambient light, exposure, fog and start/end camera
  keyframe positions/FOV, with Preview real frame, Add scene, Update linked
  scene and Reset scene; a widget test pins the generated `or.scene3d/1` JSON.
- **Matte model removal verb.** `or matte remove --model u2netp|isnet-general`
  deletes the installed weights from the verified host store so model
  installation/removal can be exercised and caches invalidate through the model
  file stamp.

### Fixed

- **Native 3D preview after reopen and transparent-still direct export.** Normal
  preview program loading now registers the project folder before compiling
  `scene3d` clips (previously only export/session loads did), so a reopened
  project previews live 3D scenes; the NV12 full-canvas shortcut refuses
  PNG/WebP/GIF/TIFF/BMP sources so transparent stills are composited instead of
  flooding the frame with their RGB backdrop.
- **Served web scene media and clip inspector facts.** A `scene3d` source
  without a file URI now maps to `or-scene3d://` / “3D scene” instead of
  throwing out of the web media page, `timeline.clips` pages use the richer clip
  parser with media facts so `hasAudio`/playback/format/animation reach the
  Inspector (making the BEATS card reachable on audio clips), and scene clips
  keep readable labels.
- **Audio-clip BEATS card reachable.** The detector card moved into a shared
  Inspector section rendered by both the visual and audio editors; its detector
  dropdown expands to fit the narrow inspector without overflowing.
- **Linux viewer texture crash under rapid project mutations.** When no preview
  frame was ready, `or_viewer_texture` returned `FALSE` from `copy_pixels`
  without setting the `GError` the Flutter engine requires; the engine
  dereferenced the null error and crashed the raster thread during fast CLI
  edits. Every `FALSE` path now sets a `GError` and a later missing update
  re-serves the last retained frame instead of warning or crashing.
- **Regression repairs from the full verification gate.** The widget-test
  gateway fake implements the new 3D/beat methods; stale Flutter expectations
  were reconciled with the immediate recovery checkpoint, the compact project
  menu, the tool-rail Media key, the 11 px type floor and the shared snackbar;
  the `or 3d` CLI action table is recognized by the verb-documentation gate;
  media-list limit and decimal-time CLI tests match the bounded-page/decimal
  contract; `tools/ffmpeg-link-probe/Cargo.lock` was refreshed offline; missing
  user-facing sentences were added for the new 3D/matting/web refusal codes;
  dead public helpers, a collapsible-if/div_ceil/chunks-exact clippy sweep and
  the capability-matrix tally (110 EXISTING_GOOD of 111) were brought into
  sync.
- Text/caption background boxes now use the shaped line box for their vertical
  extent, so the backing box wraps the glyphs instead of starting under the
  baseline (regression test added).

## 2026-12-18 — Assistant workspace refresh and video-workflow fixes

### Fixed

- **Agent workspace guides now refresh on content change.** The bundle carries a
  SHA-256 fingerprint and version 22; an existing installed workspace replaces its
  framework docs/tools when either changes. The 2026-12-18 guide refresh had been
  stuck behind an unchanged bundle version, so the Assistant lacked the new
  `--gain-curve`, shader and transition flags.
- **A stale or broken `or` CLI path no longer blocks the Assistant.** Packaged
  builds probe the saved CLI with `or version --json` and fall back to the CLI
  bundled beside the app; connection errors include the ACP `details` and stderr
  tail instead of only “Internal error”.
- **Desktop and served-web Assistants no longer share one project pointer.** The
  served page writes `project.web.json`; the desktop keeps `project.json`, so a
  web project cannot redirect desktop `tools/or --attach project.json` calls.
- **Recovery keeps the newest revision and restores a project blocked by a
  recovery checkpoint.** A 350 ms debounced checkpoint follows each dirty
  revision (including CLI changes arriving through project events), requests made
  during an in-flight checkpoint coalesce, exit flushes it, and tab restore runs
  the interactive recovery dialog instead of silently dropping the tab.
- **Crash diagnostics.** Flutter uncaught/binding/platform errors and Rust panics
  (with backtrace) are appended to `opencut-reinforced-errors.log` in the temp
  folder.
- **Assistant panel and CLI contract.** The session/workspace/model controls sit
  in one compact row so the transcript has usable space at 1280x720; a background
  job tool result is labelled “Background” instead of “Done”; time arguments
  accept decimal seconds as promised, and out-of-range page limits name their
  allowed range.
- **Video-production guardrails.** The desktop/web personas and workspace guides
  require asking for missing named assets, building from real OR project data and
  effects, and reporting absent capabilities instead of rendering a simulated OR
  UI/editor in Canvas/Chromium.

## 2026-12-03 — 0.1.32, and the end of MIT

**The repository is GPL-3.0-or-later from 2026-12-02 onward. Everything before it is
MIT.** The owner chose that boundary deliberately: the licence on a commit is the one
that applied when it was written, so no earlier snapshot is retroactively relicensed
and nothing in the history is withdrawn. GPLv3 terms apply to this version and every
later one.

The copyright check behind it: the history's commit identities are the owner, the DSH
ACP workers and agents he ran on his own machines, and GitHub's dependabot — no pull
request from another person was ever merged (every one of the 19 merge sources is
`huou07/*`), so the owner is the only human copyright holder and can make the change.

**Version 0.1.32.** 0.1.30 and 0.1.31 were version bumps that were never tagged or
published; 0.1.29 remains the published line. See
`docs/reference/release.md`, which now says that in as many words rather than leaving a
reader to infer it from the tag list.

Also in this stretch, and unrelated to the licence:

- **`or version` reports the licence** it is distributed under, as an SPDX string, so a
  script or a support exchange does not have to open the repository to answer it.
- **The documentation tree is two routing levels instead of four.** Platforms are one
  page per OS; evidence is written by the day and read by MONTH
  (`docs/evidence/YYYY-MM/README.md`), and `docs/evidence/README.md` went from 140 KB to
  1.3 KB. The reason was not size: **55 December receipts were reachable from no index**
  while the routing gate reported PASS, because evidence pages are exempt from the
  must-route rule — an exemption that is right about the receipts and was wrong about the
  index to them. `scripts/check_doc_routing.py` now fails a dated folder with no month
  index, and a receipt its month index does not list.

## 2026-12-02 — licence change

**The repository is now GPL-3.0-or-later.** It was MIT up to and including
2026-12-01. Code from before the change is relicensed under the new terms by the
copyright holder; there is no dual licence and no per-file relicensing work,
because one holder owns the whole tree.

What this means in practice:

- Use, study, share and modify OR freely. A DISTRIBUTED modified version must
  carry the same licence and offer its corresponding source.
- The product's dependencies, media, fonts and companion engines keep their own
  terms. Permissively licensed components remain compatible; GPL-2.0-only
  components are not, and `src/tools` such as the Linux FFmpeg build are checked
  against that rule — see `docs/reference/security-licensing.md`.
- `scripts/licence_audit.py`'s permissive allowlist is unchanged and is now a
  CONSERVATIVE FLOOR rather than the licence rule. A GPL-3.0 crate would fail it
  while being compatible with the product; that change has to be deliberate.

The `LICENSE` file now carries the full GNU GPL version 3 text (674 lines plus a
copyright header naming the program and the year), and `scripts/check-repo.sh`
checks for that text, not for the word "MIT".

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions
follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once stable
releases exist. See [docs/reference/release.md](docs/reference/release.md) for how a release is
produced, and [docs/reference/roadmap.md](docs/reference/roadmap.md) for what the
product still needs.

## 0.1.29 — 2026-11-09

**An export that failed is fixed at the cause, and companion tools can be set up
in the app.** 0.1.28 only made the failure readable; this release removes it.

### Fixed

- **Export failed with "FFmpeg operation failed: Operation not permitted" on a
  timeline whose source video declared an audio track with no audio packets.**
  The renders produced by the assistant workspace are FFV1 in Matroska with a
  `pcm_s16le` stream of zero packets, and Matroska indexes only video
  keyframes, so seeking that stream answered `-1`, which FFmpeg reports as
  "Operation not permitted". The decoder now seeks the container time base and
  falls back to decoding from the start, so an empty declared track reads as
  silence instead of aborting the export. Regression fixture
  `crates/or_media/tests/fixtures/or-ffv1-empty-audio.mkv` and the test
  `software_decoder_treats_a_track_with_no_audio_packets_as_silence`.
- **Windows could ask which program to use to open `cmd` during an update.** The
  host seam opened every target through `cmd /c start`, which makes the shell
  parse the path. Executables and installers now start directly, and documents
  and folders go to the shell's protocol handler, which takes the path as an
  argument and parses nothing.
- The assistant settings dialog reported "not found" for a harness whose CLI is
  installed but whose ACP adapter is not. It now names the CLI it found and the
  adapter command that is missing, and it detects as soon as the dialog opens.

### Added

- **Set up here**: a companion tool whose catalog entry states an install
  command can be installed from Settings → Companion tools, with the command's
  output shown in the panel. A successful run re-checks the tool, so the state
  on screen is what the probe found. `npm` packages that are installed globally
  get an **Uninstall** button that runs the matching `npm uninstall`.
- `or tools setup <id>` and `or tools remove <id>` do the same from the command
  line, so an agent has the same reach as the buttons.

## 0.1.28 — 2026-11-09

An export that failed because the destination folder refused the write used to
stop with `Operation not permitted (os error 1)` and nothing else, which leaves
the owner no way to tell a protected folder from a full disk.

### Fixed

- **Export names the folder it could not write in.** The writer stages beside
  the destination, and that failure is now reported with the folder path plus
  what to do ("Choose a folder inside your home folder, such as Movies, or
  allow this app to write there in System Settings"). Verified on macOS by
  driving the app against a folder that refuses new entries; measured before
  the change, the same export printed only the OS error.
- **The destination is checked before the job starts.** `or export` and the
  export dialog now answer immediately when the folder refuses a new entry or
  the chosen file cannot be replaced, instead of rendering frames first and
  failing at the end.
- **The export panel opens in Movies** rather than wherever it was last used.
  Desktop, Documents and Downloads are withheld from an app until the owner
  allows it, and an ad-hoc signed build can look like a new app to that
  decision after every update; Movies needs no grant.
- **A failed export is readable.** The same explanation is repeated as a notice
  with a Dismiss action, because the top bar keeps only a short line and drops
  its text entirely on a compact layout.

## 0.1.27 — 2026-11-09

The first public build since 0.1.21. 0.1.24–0.1.26 were local iterations that
were never tagged; everything they added is in this build.

### Added
- **Companion tools have a surface instead of a scavenger hunt.** Settings →
  External tools lists ten programs — FFmpeg, Node, SVGO, Inkscape, Blender,
  Audacity, Remotion, Motion Canvas, a Lottie renderer and a glTF renderer —
  probes each one for presence and version, says honestly what OR does with it,
  and prints the install command for the current platform when it is missing.
  A ready tool runs from the same place or from `or tools run`, and a
  project-scoped tool is read from the project that owns it rather than from the
  machine.
- **A companion result keeps its origin.** Writing a result through
  `or tools provenance write` (or the matching MCP tool) stores a
  `<media>.orprovenance.json` beside the media. The library shows "From
  <tool>", the origin dialog shows the source project, the manifest, the exact
  command and the tool version, and that record survives insertion into the
  timeline. `or tools provenance read --json` returns the same record to an
  agent.
- **Lottie and glTF render through sidecars, not through the core.** Two
  browser-sidecar scripts (`scripts/lottie-render`, `scripts/gltf-render`) drive
  a Chromium page with puppeteer and three.js, write a video, and record their
  provenance like any other companion tool. The alpha-preserving
  `scripts/lottie_frames.py` route ships beside them for image sequences.
- **An agent can plan an edit and have it land as clips.** `or.edit-plan/1`
  documents are reviewed in the app before anything touches the timeline, and
  creative directions (bundled and user-kept) feed that plan.
- **A Flatpak build ships** beside the DMG, the `.deb` and the Windows
  installer, with the audio socket its mixer needs.

### Changed
- **Performance answers one question: what should this machine use.** The
  chooser collapsed to the single machine-fit mode, and re-detecting a backend
  no longer reports a stale check time.
- **The encode benchmark measures every profile** and splits the 4K stage rows,
  so a regression is attributed to decode, scale, composite or encode instead of
  to "export".

### Fixed
- **A 4K timeline scaled to 1080p is slower on purpose, and now it is explained
  in `docs/reference/export-performance.md`:** the scaler runs inside FFmpeg's
  decoder, measured at 10.0 ms, 12.6 ms and 18.6 ms per frame on the three
  reference hosts.
- **The bundled `whisper-cli` is built for macOS 13**, not for whatever SDK
  happened to build it, so the DMG no longer refuses to launch on an older Mac.
- **The compact top bar no longer overflows** at the 320×440 guard viewport; the
  redundant brand mark gives its room to the title below 360 px.
- **`remotion` and `motion-canvas` show an install command on macOS and
  Windows**, which they previously did not, and a project-scoped tool now says
  where to run its setup command instead of claiming a project appears by
  itself.
- **The advanced clip sheet's Close button is keyed** like every other control
  in that sheet.
- **A tiny canvas no longer claims the machine has no H.264 encoder.** Windows
  Media Foundation refuses an MP4 smaller than 48×48 while the capability probe
  opens every candidate at 64×64, so a 32×32 export used to say "this machine
  has no working H.264 encoder" on a host that had just written three files. The
  plan now carries the encoder's canvas floor and names it.
- **The Motion panel stops overflowing a short rail.** The four starter cards
  are a chip strip and the asset rows keep their viewport, which is what pushed
  imported images out of reach on Linux at 320×419.
- **Every package now carries its licence texts.** The Windows ZIP shipped
  FFmpeg, libvpx, Opus and `whisper.cpp` binaries with no licence files; the
  stager writes them, and the release workflow fails if a published archive is
  missing one.

## 0.1.23 — 2026-11-08

### Added
- **Stagger one entrance across a selected row of clips.** With two or more
  video or text clips selected, the timeline toolbar (and the `A` key) opens one
  dialog for the preset and a 0-0.5 s offset, then writes each clip's entrance
  in timeline order so a title sequence cascades instead of appearing together.
  Every clip is still an ordinary animation command: its keyframes stay editable
  in the inspector and one undo removes that clip's entrance. Clips too short to
  hold their delay plus a 50 ms entrance are left unchanged and counted in the
  confirmation. The four presets moved into `clip_motion_presets.dart` so the
  inspector and the stagger action cannot drift apart.

## 0.1.22 — 2026-11-07

### Added
- **Four starter compositions ship in the app.** The Motion panel now opens on
  a short list — title card, name bar, end card, quote card — instead of a blank
  canvas. Choosing one copies an ordinary `.ormotion.json` document into the
  motion library and opens it through the same import path as any authored
  scene, so it can be edited, saved and rendered like one; **Add to timeline**
  materialises it with the existing renderer. A Rust lane
  (`crates/or_motion/tests/starter_scenes.rs`) fails if the schema moves away
  from the bundled documents, and a `motion-starter` journey drives the whole
  flow on macOS, Linux and Windows.

### Changed
- **The export no longer blocks the render thread on its own NV12 readback.**
  The colour conversion and the buffer map are queued, and the writer thread
  waits for that submission before handing the planes to the encoder, so the
  render thread decodes and rasterises the next frame while the GPU converts
  this one. Measured with one text layer at 1080p: Debian 107.9 → 190.6–201.2
  fps (1.77×, byte-identical output), Windows 81.7–82.6 → 105.2 fps, macOS
  inside its own run-to-run spread. No new dependency; the queue holds at most
  `EXPORT_RENDER_AHEAD` screens.

## 0.1.21 — 2026-11-06

### Added
- **A keyboard shortcut sheet.** Press `?` (or `Ctrl/⌘ /`), or pick **Keyboard
  Shortcuts** in the command palette, and the app lists every binding it
  installs, grouped by what a person is trying to do. The library's Guide tab
  points at it. A test compares the sheet with the shell's shortcut map, so a
  binding cannot ship unlisted.
- A `shortcut-sheet` real-app journey (`scripts/ui_scenarios/shortcut-sheet.json`).

### Fixed
- `?` is bound as Shift plus the slash key. Binding the `question` logical key —
  which is what it looks like it should be — would never fire, because the
  logical key stays slash and only the character becomes `?`.

## 0.1.20 — 2026-11-06

### Added
- **A batch import can be stopped.** Importing a folder of two hundred files
  used to be all-or-nothing: the top bar counted `Importing 2 of 200 · name…`
  and every other action answered "Another project action is still running."
  The bar now carries a stop button next to that line. The file already in
  flight finishes and keeps its place, nothing after it is attempted, and the
  closing line says what happened, for example "Imported 12 selected files, then
  stopped; 188 were not added." Failures seen before the stop are still named.

- **Scenes can carry a real easing curve.** Motion and camera keys accept a
  cubic Bézier `easing_curve` next to the four named easings (scene schema
  version 4), so an entrance can lead fast and settle slowly, and an emphasis can
  overshoot and return. The curve is authored in the file or by the agent; older
  scenes keep rendering exactly as before.

### Fixed
- **The top bar no longer overflows while an import runs.** Holding a long
  transient line and a stop button in one row pushed the bar 168 pixels past a
  1280-wide window; the line now shrinks and ellipsises instead.

## 0.1.19 — 2026-11-06

### Added
- **The real app is driven on Windows too.** `scripts/or_ui.py --target windows`
  runs the same semantics scenarios as macOS and Linux through
  `flutter test -d windows`. The Windows workspace chrome, the library tour, the
  Resources and updates section and the speech-runtime install/remove journey
  all pass on the real Windows build.

### Fixed
- **The machine panel no longer spins.** The "This machine" panel ran its memory
  probe and its disk probe one after the other, and on Windows each one is a
  PowerShell launch, so the panel showed a spinner for the length of two process
  startups. Both probes now run together, and a probe that fails prints "This
  machine could not be read: …" instead of leaving the row empty forever.
- **Eighteen scenarios named a fixture on their author's Mac.** A
  `copy:/Users/meomeo/...` fixture staged nothing on any other host, so those
  scenarios could only ever pass on one machine. They now name a
  repository-relative path.

## 0.1.18 — 2026-11-06

### Fixed
- **The Windows installer can uninstall itself while the app is running.** Inno
  runs `PrepareToInstall` for an install but not for an uninstall, so a silent
  uninstall over a running copy exited 1 and left every file in place, and a
  build that only stopped the process exited 0 but left the DLLs for the next
  reboot. `InitializeUninstall` now stops the app and waits until Windows has
  released its image sections before the uninstaller touches a file. Verified on
  the Windows host on a fresh install: uninstall over a running copy removes the
  program and keeps the user's projects. Nothing else changed, and no macOS or
  Linux behaviour is affected; a patch release is cheaper for users than asking
  them to kill the app by hand before uninstalling.

## 0.1.17 — 2026-11-06

### Added
- **The performance budget runs, and reports, on all three desktops.**
  `scripts/bench_quality.py` reaches a verdict on macOS, Debian and Windows from
  one commit, prints the host it measured, and gives a row its own baseline
  instead of a loosened default where the machine's hardware explains the
  number (the Windows single-threaded raster and save rows).

### Changed
- **The saturation lane measures OR's pool, not the operating system.** The
  policy for the artifact worker count lives in `or_core` (the bridge delegates
  to it), so the app and the lane cannot drift; the lane now saturates that pool
  with twelve jobs waiting behind it. The same lane reported a 29.7-33.8 ratio on
  a ten-core Windows laptop before and 1.08 / 1.27 / 1.43 on macOS / Debian /
  Windows after, with the 6.0 ratio budget unchanged.

### Fixed
- **A saved CLI path that no longer exists no longer disables the assistant.**
  The stored path can outlive the build it named; detection now decides instead,
  and the run harness names the debug CLI it built (`OR_CLI_PATH`), so
  `assistant-panel` can judge the panel rather than the machine.
- **The Windows installer can update a running app.** It stops the running
  executables before it replaces files instead of retrying a locked DLL and
  rolling back with no message; a fresh install, an upgrade over the running app
  and an uninstall were all exercised on a Windows 11 host.
- **A package cannot ship a stale CLI.** The Windows lane rebuilds `or_cli` and
  the provider before staging, and the stager refuses a staged `or.exe` whose
  version disagrees with the workspace.
- **The benchmark crashes on Windows are gone.** No unconditional `pgrep`, the
  configured FFmpeg `bin` is prepended so the DLLs load, the test binary is
  filtered to `.exe`, and the clean-up fixture probe looks for `ffmpeg.exe`.
- **Two scenarios only ran on the machine that wrote them.** `export-long`,
  `mov-import` and `media-decode-refused` imported files under `/tmp` that nothing
  generated; they now import small checked-in fixtures whose generating command
  and SHA-256 are recorded, and `track-reorder` matches the label the track lane
  really produces.
- **A complete run is not reported as a failure.** When the macOS tool refuses to
  bring the window forward during teardown, the harness still passes a run whose
  transcript is complete, and it writes the runner's exit code into its log.
- **A command pressed in the frame a dialog closes reaches its action.** The
  shell no longer treats the focus node of a torn-down text field as owning the
  keyboard.

## 0.1.16 — 2026-11-05

### Added
- **A guided first project.** Simple mode is on by default: the timeline toolbar
  names the next step (import, first clip, title, audio, export), the export
  dialog asks what the file is for instead of which codec, and composition
  guides (`G`) show the action- and title-safe areas without ever reaching the
  export. Every step writes the ordinary command, so a beginner and a
  professional edit the same project.
- **Scene typography (MotionScene schema version 2).** A text node sets its own
  font, weight, alignment, line height and tracking, and an explicit `size` is a
  real text box, so titles wrap and anchor instead of shrinking. Project text
  clips reach the same two metrics from their own dialog.
- **Scene shape style (schema version 3).** A rectangle carries a corner radius
  and any shape a two-stop gradient, so cards, chart panels and lower thirds are
  styled in the scene language instead of being drawn as hard-edged blocks. The
  inspector steps the radius.
- **The app states the machine it will render on.** Settings → This machine and
  the first-run panel report the CPU class, memory and the measured export
  formats, with the 4 GiB headroom rule stated rather than hidden.
- **Export formats are measured, not assumed.** The engine reports which encoder
  the build actually has, the dialog filters profiles by that answer, and a
  caveat replaces the choice instead of failing at the end of a long export.
- **Optional components can be removed.** Setup deletes exactly the files it
  installed (recorded in a manifest), refuses to touch anything a user added,
  and says so when there is no record to act on.
- **Library credits.** Library → Guide lists the licence, origin and permitted
  use of every bundled font and generated asset; the Text and Sound tabs name
  their licence beside the content.

### Changed
- **Preview and export share one picture.** A parity test renders the same frame
  through the viewer path and the export path, decodes the export the way a
  player does and refuses more than a 30 dB difference (measured 62.6 dB on
  Apple Silicon and on Intel under Mesa).

### Fixed
- **Scene image loading refuses rooted paths on Windows.** A path such as
  `\Users\me\pic.png` is not `is_absolute()` there, so a scene could read
  outside its own folder; the loader now refuses `has_root()` as well.
- **The packaged Linux lane uses the root it was handed** instead of an
  unexported variable, and it now runs end to end with the pinned FFmpeg 8 and
  codec prefixes: the `.deb` is built, installed, launched and shown to export a
  VP9+Opus 1080p file that an independent `ffprobe` decodes.
- **The Windows package stages the runtime it is asked for**, accepts a real
  Python on a host whose `python3` is a Store alias, and the lane runs under
  pwsh 7.

## 0.1.15 — 2026-11-05

### Added
- **Library: templates, text looks, generated sound effects and an in-app guide.**
  A new `Library` destination on every desktop, browsable without a project. A
  template sets its own canvas and frame rate and places its starter text through
  the ordinary timeline command; a text look states its real font, size, weight,
  alignment and anchor rather than promising one; a sound effect is synthesised
  as a real 16-bit PCM WAV and imported through the media command; the guide
  covers start, import, edit, text, audio, export, shortcuts, files and
  troubleshooting and renders `Cmd` or `Ctrl` from the platform seam.
- **First-run panel on Home** that explains where media lives, that a project is
  one atomically saved `.orproj` file, and that export runs locally with the
  hardware encoder when the machine has one. Dismissal is remembered, and an
  unreadable preference file shows the panel rather than hiding it.
- `or project create --file PATH --name NAME [--json]`, so a script or an agent
  can start a project headlessly and get the same refusal the app applies when
  the destination already holds one.
- `scripts/bench_export.py`: portable `decode`/`render`/`full` export rows for
  MP4, WebM and Matroska at one picture size, on any desktop, with the FFmpeg
  prefix and library path resolved automatically.

### Changed
- **Parity is the product rule.** macOS, Windows and Linux are all acceptance
  targets over one codebase; `docs/architecture/platforms.md`,
  `docs/reference/roadmap.md` and `docs/operations/workflow.md` now say so, and
  the workflow records the one-pull-request, one-CI-run release rule.
- The NV12 readback path pools its two textures and one staging buffer instead of
  allocating them per frame, and issues one submit and one wait instead of two.
  Measured on the local MacBook at 1920×1080: NV12 render 89.7 → 96.3 fps, full
  MP4 export 81.3 → 87.0 fps.

### Fixed
- **MP4 export failure named nothing.** A build with no usable H.264 encoder
  returned FFmpeg's bare `Invalid argument`. It now names the encoder that did
  not open and points at WebM or Matroska.
- **A template's starter text was silently dropped.** The insert ran while the
  shell still held its project-action lock; the overlays are now placed after the
  create action releases it, which two widget tests guard.
- **The first-run panel could stay hidden when the preference read stalled**, so
  a beginner saw a bare Home screen. A bounded timer now shows it anyway.

## 0.1.4 — 2026-11-02

### Added
- **Linux x86_64 `.deb` and Windows x86_64 `.zip` release packages** next to
  the macOS Apple Silicon `.dmg`. All three ship the same Flutter app, the same
  Rust core and the same command surface; only the native adapter and packaging
  layer differ. Each package carries its own FFmpeg 8.1.3 runtime, codec licence
  notices, the `or` CLI and the assistant workspace, so no developer toolchain is
  needed to run it.

### Changed
- The Windows build is produced by `scripts/run_windows_lane.ps1` and
  `scripts/stage_windows_bundle.ps1`, which the hosted Windows job now runs
  unchanged. The real-machine lane and CI therefore share one build and one
  staging procedure instead of two copies of the same steps.

### Fixed
- **Windows IPC served one client at a time.** The named-pipe accept loop ran
  every request on the accepting thread, so a query arriving while a motion
  scene rendered waited for the render; a shutdown request also left the loop
  parked in `ConnectNamedPipe`. Each connection now gets its own handler thread
  and a shutdown wakes the loop with a connection. This is what made
  `a_motion_render_does_not_block_queries` fail on Windows only.
- **The release gate could pass on a red platform.** `release-gate` now requires
  the macOS, Linux and Windows jobs (plus the Rust, Flutter static and descriptor
  boundary jobs) and rejects `skipped`, `cancelled` and `neutral` results, so a
  missing native platform can no longer leave the gate green.
- **The packaged journey and the Linux UI preflight drove controls the editor no
  longer has.** They tapped `timeline-add-audio-track`, `timeline-undo` and
  `timeline-add-video-track`, dismissed a clip dialog that is now a selection
  surface, and read the save control as a `TextButton`. The import step also
  tapped a disabled button while the shell was still opening the project, which
  looked like a 1080p H.264/AAC import timeout on Linux CI. The tests now use the
  create menu, the current save/undo controls and a key-based readiness wait.
- The local lane gives benchmark binaries the pinned FFmpeg library path and
  builds the motion raster test, so the performance budget reports measured rows
  instead of `UNVERIFIED`. The packaged journey refuses to run when
  `OR_PACKAGED_MEDIA_RUNTIME_DIRECTORY` is unset rather than staging into the
  current directory.
- The CLI export argument test used Unix-only paths, so on Windows it asserted
  the absolute-path error instead of the error under test.
- **The Linux build linked the host FFmpeg.** `libor_app_bridge.so` came out
  with `NEEDED libavutil.so.59` because another dependency's pkg-config search
  path preceded the packaged prefix, so the editor refused to export with the
  approved-runtime message. `scripts/configure_linux_cargo_for_ffmpeg.sh` now
  writes the pinned prefix into rustflags ahead of every build-script search
  path, and both the lane and the hosted Linux job call that one script.
- **`or_media` did not compile for the desktop Windows target.** The SAF
  seekable-media probe was declared unconditionally while the capability it
  takes is Unix-only; the helper is now gated to the platforms that have it.
- **Windows could not build the bridge through the Flutter hook.** The hook
  runs cargo with an empty environment, so the FFmpeg build script fell through
  to pkg-config; `scripts/configure_windows_cargo_for_ffmpeg.ps1` pins the
  prefix in the cargo config the hook reads. Staging also needs PowerShell 7 and
  the Debug bundle the journey actually runs, both of which the lane now
  guarantees.
- **The close-project control was enabled while a project action was in
  flight** and silently ignored the click, which is what stalled the Windows
  journey after reopening a recent project. The control is disabled while the
  shell is busy, matching the save control.
- The packaged journey's missing-inspector phase asserted a message the app
  cannot show while the in-process decode fallback exists; it now asserts the
  refusal the reader actually sees and that no media joins the library.
- The bounded Linux preflight builds its own bundle, so the lane now stages the
  packaged runtime for it instead of relying on whatever an earlier step left
  behind; the release lane can therefore build a release package and still run
  the preflight.

## 0.1.3 — 2026-11-02

### Added
- **Agent toolkit: the CLI now covers every project edit.** New verbs:
  `timeline set-clip-visual` (transform, crop, opacity, effects, transitions),
  `timeline set-clip-audio` (gain, pan, fades), `timeline set-clip-playback`
  (speed, reverse, freeze), `timeline set-canvas`, `timeline move-clips`,
  `media get`, `captions export`, and `export start|status|cancel`. Canvas,
  group moves, per-clip settings, subtitle files and export were app-only; an
  agent working in the installed workspace can now do them through the same
  validated command path the editor uses.
- **MCP parity**: the `or` server gains `set_clip_visual`, `set_clip_audio`,
  `set_clip_playback`, `set_canvas`, `move_clips`, `media_get`,
  `captions_export`, `export_start`, `export_status` and `export_cancel`, plus
  `run_cli`, which runs any `or` verb with the same attach and JSON flags so no
  operation is left without a fallback.
- **Agent workspace**: new `docs/export-and-delivery.md`; the timeline, captions,
  CLI-first, media, workspace and troubleshooting guides document the full surface
  instead of calling these operations app-only.

### Changed
- `or --help` lists every timeline verb with its flags and units (milli-canvas,
  milli-degrees, basis points, millidecibels) instead of a partial list, and the
  unknown-action error names the same set.
- Workspace bundle version 17 refreshes the framework files on the next assistant
  connection.

### Fixed
- The unknown-timeline-action error no longer omits verbs the CLI accepts, and
  `--help` no longer hides track, clip, trim and playback verbs.

## 0.1.1 — 2026-11-01

> The published 0.1.1 image predates the bundled FFmpeg and speech-runtime
> fixes below. Install 0.1.2 or later; the in-app **Resources & updates**
> panel can download it.

### Added
- **Project canvas**: a landscape, portrait or square composition shape chosen from
  the viewer header (YouTube 16:9, HD, 4:3, TikTok/Reels/Shorts 9:16, Instagram feed
  4:5, square) or matched to the first clip. The canvas is an undoable project
  command, persists in `.orproj` as schema 9, drives preview and sets the export
  shape. Projects without one keep the previous automatic size.
- **Export resolution**: the export dialog now names profile, quality and
  resolution together — match project, 2160p, 1440p, 1080p, 720p or 480p — and a
  short side keeps the canvas shape (a 9:16 project at 1080p exports 1080 × 1920).
- **Full preview transport**: full screen now has play/pause, ±5 s, a scrub bar,
  elapsed and total time, speed and exit; controls fade while watching and return
  on pointer movement or any transport key. The docked viewer gained ±5 s buttons,
  a 0.25×–2× speed menu and `[`/`]` shortcuts.
- **Decoder-aware import**: a codec the running build cannot decode is refused at
  import with `UNSUPPORTED_CODEC` instead of being admitted and failing on the
  first preview frame.

### Changed
- Pressing play with the playhead at the content end now replays from the start.
- Timeline snapping threshold doubled, from 1/8 s to 1/4 s, so a coarse drag snaps
  more readily; the exact-boundary tests moved with it.
- Import now accepts the broad profile: Matroska/WebM with AV1, VP8/VP9, H.264,
  H.265, FFV1, ProRes, MJPEG, MPEG-4 and similar video plus AAC, Opus, Vorbis,
  FLAC, ALAC, AC-3/E-AC-3 and PCM audio; MOV/MP4/M4V, WAV, MP3, Ogg, FLAC, AIFF and
  AVI containers; PNG, JPEG and WebP stills. Folder import includes those
  extensions.

### Fixed
- **FFmpeg runtime in packaged builds**: packaging now stages the pinned LGPL
  FFmpeg 8.1.3 runtime instead of Homebrew's GPL build, removes any stale ABI or
  GPL codec library from an earlier package, and refuses to sign a bundle whose
  `libavutil` does not report `LGPL version 2.1 or later`. The macOS release
  workflow builds the same pinned prefix, and `scripts/stage_macos_ffmpeg.sh`
  reproduces it locally. The pinned profile also enables the `mov` muxer required
  by the MP4/VideoToolbox export path, and the decoder list now covers the documented
  import profile (HEVC, AV1, VP8, ProRes, Vorbis, FLAC, ALAC, AC-3/E-AC-3, PCM and
  Ogg/FLAC/AIFF/AVI demuxers). This fixes `the approved LGPL FFmpeg runtime
  could not be loaded` on the first viewer frame or export in the new DMG, and the
  MP4 export failing with an argument error.
- **Bluetooth headphones**: preview used to fail with "The default output device
  does not support stereo f32 audio at 48 kHz" whenever the default device offered
  another sample format, channel count or rate. Audio output now picks the closest
  usable device configuration and adapts channels and sample rate, while the
  timeline clock still runs at 48 kHz.
- A narrow viewer no longer overflows its transport row; optional skip and speed
  controls drop out instead of clipping the time readout.
- The viewer header no longer shows the texture size as if it were the project
  shape; the canvas control replaces that badge.

## 0.1.2 — 2026-11-01

- **Resources & updates**: Settings → Resources & updates (also a Home quick
  action) reports whether FFmpeg, the local speech runtime and the `or` CLI are
  bundled, links to the assistant harness, opens the speech-model manager when a
  project is open, and checks the public GitHub release. A newer DMG can be
  downloaded to Downloads, checksum-verified when GitHub publishes a digest, and
  opened for drag-to-Applications; the app never replaces itself silently.
- **Clean-machine setup path**: a packaged build now distinguishes a missing
  runtime from a missing optional resource and points at the latest signed image
  for repair instead of failing with an unexplained FFmpeg or caption error.
- **Release checksum**: the macOS release publishes `SHA256SUMS.txt` beside the
  DMG, and the release job writes install, requirement and limitation notes.

### Added
- **Opt-in update check**: it calls the public GitHub Releases API only when the
  user presses **Check for updates**, and never checks in the background.
- **Viewer zoom**: the viewer header and full-screen controls offer Fit, 25%, 50%,
  100% and 200%. The zoom is presentation-only: it scales the picture and never
  changes the project, its revision or the frame the runtime is asked for.
- **Motion presets apply to a selected object**: a `motion` library asset can be
  applied to the chosen canvas node from the Motion panel. It writes one property
  track through the validated scene-edit path, replacing an existing track for
  that property rather than duplicating it.
- **Packaged local speech runtime**: the macOS release pipeline builds pinned
  whisper.cpp v1.9.4 and the provider adapter, the packaging script copies both
  beside the app and refuses an image that asks for them without them, and the
  speech-model picker offers a **Download** action on each not-installed row.
  A build without the runtime now says so and disables **Use model** instead of
  leading to a download it cannot run.
- **Helper lookup follows PATH and Resources**: `whisper-cli` and the provider are
  found beside the executable, under the bundle's `Resources`, or on `PATH`, so a
  system install documented in the local guide is actually reachable.
- Packaged builds now carry the whisper.cpp and FFmpeg third-party notices.
- **Prompt-driven background music**: the Generate music dialog accepts a free
  sentence in Vietnamese or English, shows the interpreted mood, tempo, length
  and drum intent, then generates exactly that bed. A tempo in bpm, a length in
  seconds/minutes and "không trống"/"no drums" are honoured; unrecognised words
  leave the controls alone instead of failing the dialog. The same prompt and
  variation are reproducible, and **Variation** reseeds the arpeggio without
  changing the readback.
- **Music prompt in the assistant workspace**: `tooling/or-agent-workspace/tools/music.mjs`
  takes `--prompt` and reads it with the same interpreter as the dialog, printing
  the same summary and `plan.notes`; `--variation` reseeds it and explicit
  `--mood`/`--tempo`/`--duration`/`--seed` still win.
- **Open a MotionScene file on the canvas**: the Motion panel opens an
  `.ormotion.json` authored by the CLI or an agent. Rust bounds the file, parses
  and validates it, and adopts its referenced PNGs into the app library first, so
  the imported scene edits, previews and materialises like a composed draft; a
  missing or unsafe image is a named refusal. A scene saved to the library can be
  reopened from its row for further editing.
- **`motion_scene_read` / `motion_scene_from_asset`** bridge functions and their
  adoption test in `or_motion::library`.
- `scripts/ui_scenarios/motion-scene-import.json` — imports a scene fixture,
  proves its objects reach the canvas, nudges one, and inserts the edited scene
  on the timeline.
- **Import batch progress**: while a batch runs, the top bar shows
  `Importing 2 of 5 · name…` with an import glyph, and a completed multi-file
  batch reports its count. A slow single file is visibly in flight instead of
  leaving the surface silent.
- **Existing-project import journey**: `scripts/ui_scenarios/existing-project-import.json`
  opens a project saved without a sequence frame rate (the shape a new project
  can be saved in), imports a real clip and proves inserting it creates the
  missing track. The harness fixture picker now copies an `.orproj` fixture into
  the scenario directory so the open path is real, and
  `crates/or_core/tests/fixtures/null-rate-project.orproj` is that shape.
- **Still-image insertion journey**: `scripts/ui_scenarios/image-import-timeline.json`
  imports a PNG with no audio or video stream into a brand-new project and
  proves it becomes a timeline clip and the first track, so the image path is
  covered by a real journey instead of only by video fixtures.
- **Assistant panel**: a right-rail tab connects to a locally installed
  DeepSeek Harness over ACP, lets the user pick the workspace and model, streams
  replies and tool calls, and renders permission prompts. The harness reads and
  edits the open project through the `or` CLI attached to the live session, with
  the `or mcp` tools as the fallback for motion insertion and the motion library;
  both use the same local IPC descriptor and validated command path.
- **`or mcp`**: an MCP stdio bridge with project, timeline, media, text, marker,
  save/undo and motion-insertion tools; `or motion materialize` renders a code
  file or scene through the app's MotionScene/FFmpeg runtime. The assistant turns
  a code file into an ordinary, editable timeline clip this way.
- An `or_core` application request and IPC route for MotionScene
  materialisation, plus focused contract, MCP and UI tests.
- Two real-app journeys: `scripts/ui_scenarios/assistant-edit.json` and
  `assistant-motion.json`, plus `scripts/ui_scenarios/motion-scene-edit.json` for
  the scene-editing journey (resize, rotate, marquee, multi-delete, undo/redo).

- **Scene editing on the Motion canvas**: the composed draft is editable in place
  — select one or many objects (click, shift-click, marquee), drag a selection,
  resize a shape from its corner grips, rotate it from the rotate grip, retitle,
  recolour, outline, change type size, add text, append library objects, delete,
  and undo/redo the draft — inline in the panel or in an expanded editor. Every
  gesture is a typed operation applied in Rust and re-validated as an ordinary
  MotionScene, so an edit can never produce a scene the renderer refuses; geometry
  is written against the evaluated frame, so an animated object lands where the
  pointer is instead of jumping by its track offset. The bridge returns the edited
  scene, its first frame and the node boxes in one call, and the draft keeps a
  32-step history that never touches project undo.
- **Motion library multi-selection**: rows can be ticked (or selected with the
  list's select-all) and added to the composition or deleted together.
- **Local multilingual captions from audio**: Generate Captions now downloads a
  multilingual whisper model once and detects Vietnamese or English
  automatically. The host-owned transcription job is also exposed to the CLI and
  agents as `or captions transcribe`, with `or timeline import-captions` applying
  a reviewed SRT/WebVTT as a new caption track. The transcript stays a proposal
  until the user applies it.
- **In-app voiceover and music**: the Audio tool exposes Generate voiceover…
  and Generate music…. The voiceover dialog speaks one line per scene with the
  chosen macOS voice, imports the WAVs, places them on a new audio track and
  imports exact captions. The music dialog synthesises a quiet royalty-free bed,
  places it, and can duck it −12 dB under a selected voice track.
- **One-step music ducking**: `timeline.clip.duck` splits a music clip at voice
  boundaries and lowers the overlapping segments in one Rust command, so the app
  and `timeline duck-clip` (and `duck_music` over MCP) produce one revision and
  one undo entry.
- **Speech-model management**: the picker shows total installed size and can
  remove a downloaded model to free disk; removing the active model falls back
  to Small. The Audio tool links directly to the picker.
- **Selectable speech models**: Base, Small, Medium, Large v3 Turbo q5 and
  Large v3 Turbo are listed in the app with their real sizes and licences; the
  user picks one, downloads it once, and the app and `or captions transcribe`
  share the choice. Installed-model listing checks presence and size, while the
  transcription job still verifies the full SHA-256.
- **Local transcription helpers**: `scripts/install_local_transcription_helpers.sh`
  copies `whisper-cli` and the rebuilt provider into a local debug bundle,
  re-signs it ad hoc, and can install a verified small model.
- **Assistant production workflow**: the installed workspace carries
  `tools/voiceover.mjs` — an offline `or-assistant-script` narrator using the
  macOS `say` voice that measures real durations, writes a timing manifest and
  SRT, and can import, place and caption the result — and `tools/music.mjs`, a
  deterministic, royalty-free background-music generator. Both are documented by
  a new workspace guide and the `or-script-production` skill.
- Empty new projects present a working **Import Media** action that reaches the
  existing platform picker and permission path, on desktop and compact layouts.
- **Folder import**: selecting a folder imports the selected files plus files in
  its nested subdirectories, through the same picker and permission path.
- **Recent project return**: a recently opened project can be reopened from the
  Home surface after an application restart; on Android the persisted recent URI
  is rebound through a fresh SAF picker grant.
- `docs/evidence/claims/` records machine-readable verification claims for
  product requirements, with the run, job, evidence class and limitations each
  one does and does not establish.

- **Motion panel render record**: after a motion clip is inserted, the Motion
  panel keeps an "On timeline · W×H · N frames" row naming the last render and a
  **Render again** action that re-materialises the same scene (draft or library
  asset) and appends the new clip. The record follows the open project — it is
  cleared on attach and close — and the panel still notices a draft edited after
  the render.

### Changed

- **The assistant rail stops rebuilding at frame rate.** While playback runs,
  the editor publishes its playhead to the assistant at most four times a second
  instead of every frame, and a context the panel already has no longer notifies
  it. A paused seek, a frame step and a clip selection still arrive at once, so
  "this clip" and "this moment" stay exact where it matters. Four seconds of
  playback now publishes 16 contexts instead of 240 panel rebuilds, measured by
  `apps/or_app/test/assistant_context_test.dart`.
- **Every viewer frame publishes faster.** The RGBA→premultiplied-BGRA step that
  every macOS preview frame takes before Flutter uploads it now writes into a
  sized buffer and uses a shift-divide instead of a per-pixel append and four
  divisions, and opaque frames skip the multiply entirely. A 1920×1080 publish
  measured 59.0 ms → 13.5 ms in a debug build and 2.8 ms → 2.0 ms in release on
  this Mac; the published bytes are unchanged.
- **Templates and Asset Library destinations removed**: both surfaced shields and
  filter chips for catalogs the product does not ship (cloud/community assets are
  deferred by the owner), which read as broken controls. The shell now lists only
  Home, Projects, Settings and the developer Editor preview; the dead screens,
  their disabled chips and the `OrSearchField` widget are gone.

- **Assistant edits the project through the `or` CLI by default.** The installed
  workspace and persona attach `tools/or` through the workspace `project.json`
  pointer, and the `or mcp` tools stay as the documented fallback for motion
  insertion and the motion library.
- **`or --attach` accepts a session pointer.** The descriptor may be named by a
  pointer file such as `project.json`; the CLI follows its `descriptor_path` on
  every call, so a command line survives a project switch. `timeline trim-clip`
  also takes `--ripple` as a boolean flag.
- **macOS Developer Preview runs unsandboxed** so the assistant can start the
  local harness and its bridge; App Sandbox cannot grant that process boundary
  (ADR 0009). Packaging now asserts the entitlement stays absent.
- **The transcription model is multilingual.** The previous English-only
  `whisper-tiny-en` checkpoint is replaced by `whisper-small-multilingual`
  (about 465 MiB, MIT, downloaded only after consent and verified by SHA-256), so
  the same local install serves Vietnamese and English with automatic language
  detection. Existing English-only installs download the new model once.
- **Documentation restructured around task routing.** `AGENTS.md` is now a pure
  index: one project sentence, one rule, and a name / when-to-use / exact-path
  entry for every document, tool and skill. The former monolithic documents are
  split into `docs/architecture/`, `docs/features/`, `docs/design/`,
  `docs/operations/` and `docs/reference/`; the superseded set is preserved under
  `docs/archive/legacy/`, and OR skills were trimmed to their OR-specific
  contracts.
- **Compact editor layout**: the compact presentation no longer repeats the
  desktop `Viewer` and `Timeline` section headers, so a 320x480 preview surface
  grows from 27.7 px to 51.7 px and the timeline lanes stay visible. Compact
  transport, timeline toolbar and view controls now meet the 44 px touch target;
  the desktop keeps its denser 40 px controls and no longer squeezes the
  timeline view controls to 33 px.
- **Add to Timeline** now inserts at the occupied timeline's content end rather
  than at the timeline origin.
- Home no longer presents the visual-only editor shell as a usable project.
- Documentation reorganised: the paused checkpoint ledger moved to
  `docs/archive/execution/`, `docs/archive/legacy/ROADMAP.md` is labelled archival, and
  `DEVELOPMENT_WORKFLOW.md` selects work from the product roadmap instead of the
  historical `NEXT` cursor.

### Added (infrastructure)

- `scripts/check_doc_links.py` — verifies that relative links in tracked Markdown
  resolve. Run by repository hygiene.
- `scripts/check_doc_freshness.sh` — verifies that documents making current
  claims carry a recent `Last reviewed` date.
- `scripts/check_claims.py` — validates claim-record schema and honesty fields.
- `scripts/check_app_bundle.py` — refuses to package a desktop Flutter bundle
  whose Dart kernel carries the integration-test listener instead of the
  application. Its hermetic checks run in `scripts/check-repo.sh`.

### Fixed

- **A local voice-cloning run could re-clone a voice whose consent had been
  withdrawn.** The local-server path heals a restarted server by re-enrolling
  the saved reference clip, but that automatic enrolment ignored the rights
  acknowledgement and then wrote `local_clone_acknowledged: true` back into the
  narration settings. Re-enrolment now requires the acknowledgement that is on
  record and a clip to enrol; a run without it stops with "tick the rights
  acknowledgement, then press Enrol voice" instead of silently cloning, and a
  re-enrolment records the new voice id and clip without touching consent.
- **Preview no longer failed where Generate healed.** After the local speech
  server restarted, pressing Preview with a cloned voice showed the server's raw
  "unknown voice" error while Generate recovered by re-enrolling the saved clip.
  Generate and Preview now share one recovery path, so an audition heals the
  same voice, obeys the same consent rule, and plays the healed sample.
- **An MP3 reference clip was uploaded as WAV.** The local enrolment form
  declared `audio/wav` for every reference clip, while the picker accepts WAV,
  MP3, FLAC, OGG and M4A and the upload is the file unchanged. A server that
  decodes by the declared type therefore failed on any non-WAV clip, including
  the automatic re-enrolment after a restart. The part now declares the clip's
  real format.
- **The editor could look frozen after a native file panel.** macOS open/save
  panels are now sheets attached to the editor window with a single-flight guard
  and focus restoration after dismissal. A panel that previously ended up behind
  the editor left an invisible application-modal session that swallowed every
  click while keyboard shortcuts still worked; a second request while one sheet
  is open now reports `FILE_PANEL_BUSY` instead of stacking another session.
- **Import Media and Add track could do nothing with no message** while another
  project action was running. The concurrency guard still refuses to stack
  commands, but it now tells the user what to wait for.

- **Text input in every field**: the shell's shortcut map no longer captures
  typing keys while a text field is focused. Backspace, Space, letters, arrows,
  Undo, Copy and Paste now reach the focused field; the native menu no longer
  owns modifier-less or ⌘Z/⌘C/⌘V equivalents. The assistant composer also lets
  an IME commit a Vietnamese composition before Enter sends.

- **Developer Preview desktop packages opened to a black screen.** The macOS,
  Windows and Linux jobs ran `flutter test -d <platform>` after building the app
  and then packaged the same output directory, which the test run rebuilt with
  the integration-test entrypoint. The application `main()` never ran and the
  window never drew. Each job now stages the application bundle before the test
  run, packages the staged copy, and verifies the entrypoint.
- The editor inspector's text fields collapsed to a height where the floating
  label overlapped its value; the fields now use a full-height content padding
  and keep the rational-time hint on one line.
- The desktop tool rail clipped `Templates`, `Captions` and `Transitions`; it is
  wider and ellipsizes rather than clipping.
- The timeline toolbar hid `Export Captions` and `Add Caption` at 1280 px with
  no visible scroll affordance; narrower desktops now use short action labels
  and the toolbar exposes a persistent horizontal scrollbar.
- The command-palette hint printed `Ctrl/⌘ K` on Linux and Windows; each
  platform now names its own shortcut.
- The empty inspector asked to "unlock the selected track" when no clip was
  selected; it now asks the user to select a clip.

## Verification

Every claim above has a dated record under [docs/evidence/claims/](docs/evidence/claims/),
naming the implementation SHA and the hosted run that verified it. Exact
measurement, platform scope and limitations are in
[docs/evidence/PRODUCT_ROADMAP_HISTORY.md](docs/evidence/PRODUCT_ROADMAP_HISTORY.md).

Physical-device performance, Android transcription, clean-machine
install/upgrade/uninstall, and ordinary-user dogfood remain unverified. Emulator
evidence does not establish any of them.

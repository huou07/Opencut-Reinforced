# Cinematic 3D scene authoring

A complete directed 3D scene is more than geometry: it has assets, a shot plan,
camera movement, blocking/character animation, lighting progression, preview
review and continuity checks. Build the scene in the open project with the `or
3d` verbs below; do not stop at a scene that merely validates or renders.

## 1. Turn the brief into a concrete plan

Read the brief and write down:

- required subjects and their parts/roles (for example `rover`, `rover_wheel`,
  `crystal_core`, `environment_rock`), scale, placement and interaction;
- environment and atmosphere: location, time of day, lighting change, fog/sky;
- a shot list with time ranges, visual purpose and the object each shot focuses
  on; shots should tile the whole duration without gaps;
- which assets exist in the library, which should be sourced under a clear
  licence, and which you must create.

Record the natural brief in the scene with `shot-add --brief TEXT` (or the
scene JSON `brief` field) and each shot's `purpose`, `title`, `focus` and
`camera_motion`. The plan lives inside the `.orproj` scene source.

## 2. Source assets

- Search the built-in library with `tools/or assets list [--query TEXT] [--kind
  sound_effect|music|font|model|animation|image|lut|template] --json`; render an
  entry with `tools/or assets render --id ID --out PATH --json`. Built-in assets
  carry their licence/credit metadata.
- User assets: `tools/or assets user add --name NAME --from PATH --kind ...`
  with `--licence`, `--author`, `--attribution`, `--origin`, `--commercial` and
  `--derivatives` as applicable; `assets user list` shows what is reusable.
- Import a model into the scene with `tools/or 3d import --file SCENE.or3d
  (--model PATH | --url URL | --asset NAME) --id ID [--position X,Y,Z]
  [--rotation X,Y,Z] [--scale N|X,Y,Z] [--author TEXT] [--license TEXT]
  [--source-url URL] [--attribution TEXT] --json`. Import copies the model and
  its external dependencies beside the scene and records provenance in the
  object's `source` metadata. Check the import with `tools/or 3d inspect-model
  --model PATH --json`; never present a partial import as complete.
- Materials/textures are fields on a scene object (`material-set`); project
  packaging copies scene material textures and model dependencies. If no
  suitable asset exists, author one with the parametric geometry/material verbs
  instead of adding a new importer or external app.
- Audio is timeline media and now portable: `tools/or media add --project|--attach
  ... --source PATH` copies audio-only files into the project's `media/` folder,
  stores a relative `project_file` source in the `.orproj`, and packages the
  audio source in the Authoring Bundle (restored automatically when a copied
  `.orproj` is opened). Pass `--author --license --source-url --attribution` for
  non-catalogue audio, or `--asset ASSET_ID` for a built-in sound. Add audio
  tracks and clips with `timeline add-track` / `insert-clip`, set gain, pan and
  fades with `timeline set-clip-audio`, and check `project bundle verify` reports
  `portable_complete: true`, `external_media_count: 0`.

## 3. Compose and animate the scene

Start from a blank scene with `tools/or 3d scaffold --preset empty --output
SCENE.or3d --name NAME --width 1920 --height 1080 --fps 30 --duration-ms N
[--brief TEXT]`, or use `--preset sunset-drive` as a starter. Use
`object-add`, `object-update`, `object-remove`, `material-set`, `animation-set`,
`environment-set`, `camera-set`, `validate`, `inspect` and `diff`. Objects can be
grouped and keyframed with the scene JSON (`animation.keyframes`) or directly
through `animation-set --id ID --keyframes JSON|PATH`; object keyframes
interpolate position, rotation (Euler degrees) and scale. Parent/child
hierarchies are the right way to animate joints, wheels, arms and camera rigs.

Set environment keyframes with `environment-set --spec JSON|PATH --keyframes
JSON|PATH` (the scene JSON keys are `environment` and `environment.keyframes`).
Animate sun direction, sun intensity/colour, ambient, sky, ground, fog and
exposure across the scene. Aim for a readable progression (for example golden
hour → sunset → blue hour) rather than a static filter.

## 4. Direct shots and cameras

Add one shot at a time, in time order, with `tools/or 3d shot-add`. It writes
both the shot metadata and ordinary camera keyframes; `shot-add` expands the
move at `--sample-ms` (default 200 ms) so the renderer, preview, export and the
web UI all use the same camera track.

```sh
tools/or 3d shot-add --file SCENE.or3d --id SHOT_ID --title "Title" \
  --purpose "Visual purpose" --start-ms 0 --end-ms 4500 \
  --move tracking --subject OBJECT_ID --focus OBJECT_ID[,OBJECT_ID] \
  --space subject --offset 2.0,1.2,-3.2 --target-offset 0,0.6,0.5 \
  --fov 42 --sample-ms 150 --brief "..." --json
```

Camera moves:

| `--move` | Camera | Subject / flags |
|---|---|---|
| `static` / `wide` | fixed around the subject midpoint | `--offset`, `--fov` |
| `tracking` | follows the subject at a fixed offset | `--offset`, optional `--space subject|world` |
| `dolly` | follows while interpolating offset | `--offset`, `--offset-end` |
| `orbit` | circles the subject | `--radius`, `--height`, `--angle-start`, `--angle-end` |
| `crane` | follows while rising/lowering | `--offset`, `--offset-end` |
| `pan` | fixed camera, aim follows the subject | `--position` (or offset from start) |
| `tilt` | fixed camera, aim sweeps vertically | `--position`, `--target-height-start`, `--target-height-end` |
| `close_up` | tight tracking framing | default close offset/FOV; override with flags |

`--space subject` interprets offsets as `[left, up, forward]` in the subject's
own yaw frame; `--space world` uses world `[x, y, z]`. `--target-offset` shifts
the aim point relative to the subject origin. New shots must start at or after
the previous shot's end (no overlaps); the previous end key is preserved as a
hard cut. `tools/or 3d shot-list --file SCENE.or3d --json` shows declared or
camera-derived shots, coverage gaps, cut jumps and camera paths. To revise an
existing shot without rebuilding the scene, run `tools/or 3d shot-update` with
the same flags and id: it replaces that shot's metadata, timing and camera
keyframes while keeping its neighbours' cut keys. Do not layer an overlapping
`shot-add`.

## 5. Preview and review from real images

- Storyboard/contact sheet: `tools/or 3d preview-sheet --file SCENE.or3d
  --out-dir DIR [--width 480 --height 270] [--samples 1|3] [--shot ID] --json`.
  `--samples 3` renders start/mid/end per shot and writes a labelled
  `contact-sheet.png` plus individual PNGs. Use `--shot ID` for one shot.
- Visual check: inspect the PNGs/contact sheet yourself when the session can
  read images. The metrics below cannot judge composition or beauty.
- Continuity/quality gate: `tools/or 3d review --file SCENE.or3d
  [--manifest manifest.json] [--width 480 --height 270] [--out report.json]
  --json`. It checks:
  - actual rendered preview luminance, contrast and clipping (`FRAME_TOO_DARK`,
    `FRAME_OVEREXPOSED`, `FRAME_FLAT`, `RENDER_FAILED`);
  - declared `focus` objects project inside frame at the shot midpoint with
    usable coverage (`FOCUS_OUT_OF_FRAME`, `FOCUS_MISSING`, `FOCUS_TOO_SMALL`,
    `FOCUS_NEAR_EDGE`, `FOCUS_LEAVES_FRAME` for boundary warnings);
  - shot plan coverage (no gaps/overlaps), camera track span, object motion
    teleports (`OBJECT_TELEPORT`) and continuity across cuts (focus object
    jumps, abrupt sun/ambient/exposure jumps, camera cut deltas);
  - optional component manifest validation against measured scene facts.
  Treat `ok: false` as not done; inspect warnings and metrics too. The report
  records per-shot camera/environment/preview/framing data and the continuity
  cut table for iteration decisions.

Iterate: adjust camera/move/framing/lighting/animation through `shot-update`,
`animation-set`, `environment-set` or object edits, re-run `preview-sheet` and
`review`, and compare the images. A clean `review` is only the technical gate;
look at the frames (face/lantern visibility, clipped edges, silhouettes, glow
size, focus near an edge are all things the metrics warn about at most). Only
after errors are gone and the images hold up should you render.

## 6. Package the project and render

1. Add/update the live scene in the project: `tools/or 3d add --attach
   project.json --file SCENE.or3d` (or `3d update --attach ... --id MEDIA_ID
   --file SCENE.or3d`); insert a clip on a video track with `timeline
   insert-clip` using its media id and the scene duration.
2. Preserve the brief, storyboard, asset sources/licences, review summary and
   editing notes in Agent Context: `tools/or project context-note --append ...`
   and `tools/or project context-sync`.
3. Check `tools/or project validate`, `tools/or project bundle verify`, and
   `tools/or timeline problems`. Scene JSON, models, dependencies, textures and
   project-owned audio are inside the project/authoring bundle; a project with
   audio can still report `portable_complete: true` and `external_media_count:
   0`. Do not rely on temporary paths.
4. Export through the running host: `tools/or export start --attach
   project.json --destination ABS_PATH.mp4 --profile mp4 --quality quality
   --json` (or `session serve` + `export start --attach descriptor.json`).
   Verify the finished file with `ffprobe` (codec, resolution, FPS, frame count,
   duration, audio stream and sample rate) and extract a few frames from the
   encoded video; a successful export command alone is not proof of image,
   continuity or audio quality. For a film with sound, also check that the mix is
   non-silent, fades at the ends, and that SFX/clips align with their intended
   times (waveform/energy windows or correlation against the SFX sources).
5. Copy only the `.orproj` to a fresh folder, open it there (`media list` or a
   session), and verify the bundle restores the audio, models, textures and
   dependencies; render/validate from the copy. The desktop/web **3D → Scene**
   panel edits individual objects, camera, environment and raw JSON, so the
   result stays editable later.

## Boundaries

- This workflow authors with OR's existing scene3d renderer and native media
  tools; it is not a Blender replacement. Do not add mesh/modeling features that
  this workflow does not need.
- `review` is a deterministic guard for framing, exposure, coverage, motion and
  lighting continuity, not an aesthetic judge; look at the previews.
- Audio-only imports become project-owned media and are packaged in the
  authoring bundle; ordinary video/image sources remain external media relative
  to the bundle and must be relinked if they move. Scene models, dependencies,
  textures and scene3d source are packaged.

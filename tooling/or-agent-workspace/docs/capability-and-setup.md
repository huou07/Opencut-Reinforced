# Capability and setup

This build carries live typed 3D scene clips, model-assisted background
removal/alpha matting (U2-Netp and IS-Net general-use) and Beat This! beat
detection. If a requested capability is genuinely not in this build or needs a
model the host has not installed, say so plainly with the exact code and next
step; Never simulate an OR feature in a separately rendered Canvas/Chromium
film, and never pass a colour key off as background removal or an externally
baked clip off as a live 3D scene.

Scope: answering "can this machine do this?" before promising a codec, an
encoder, a voice or a 3D scene, and telling the user where to fix a missing
piece. This guide is about facts you can observe, not about a feature list.

## What you can ask the binary

| Command | Answers |
|---|---|
| `tools/or version --json` | app name, version, core API version. |
| `tools/or health --json` | whether the core is healthy. |
| `tools/or capabilities --json` | the core API capability ids this build exposes. |
| `tools/or media probe --file PATH --json` | one file's containers, streams, codecs, pixel formats, durations. No project needed. |
| `tools/or export status --job JOB_ID --json` | real progress of a running export. |

`capabilities` is deliberately small: it lists the core API surface, not the
media codecs. There is no command that prints a codec table, and inventing one
from memory is the failure this guide exists to prevent. A codec is "supported"
on this machine only when a probe of a real file of it succeeds and the file
imports.

## Order of operations before promising quality

1. Probe the source: `media probe --file PATH --json`. Read `format_name`, each
   stream's `codec_name`, `width`/`height`, `avg_frame_rate` and audio
   `sample_rate`/`channels`.
2. Import it: `media add --source PATH --json`. Import proves a decode of the
   first video frame, so a successful add is stronger evidence than a probe.
   Audio-only files are copied into the project's `media/` folder and packaged
   in the Authoring Bundle; record non-catalogue credit with `--source-url`,
   `--author`, `--license` and `--attribution`.
3. Only then describe the result to the user. If import fails, report the code
   and the fix; do not retry the same file with a different claim.

## Import refusal codes and what to say

| Code | Meaning | What the user does |
|---|---|---|
| `UNSUPPORTED_CONTAINER` | the container is not in the shared profile. | Re-encode or convert to MP4/MOV/MKV/WebM, WAV/MP3/FLAC/M4A, or PNG/JPEG/WebP. |
| `UNSUPPORTED_CODEC` | the codec is outside the profile, or this build has no decoder for it. | Same; H.264 or VP9 always imports. |
| `DECODE_UNAVAILABLE` | a decoder exists but this machine cannot run it (AV1 on Apple silicon is the known case). | Import an H.264 or VP9 version, or use a machine whose decoder works. |
| `SOURCE_NOT_FOUND`, `SOURCE_UNAVAILABLE` | the path moved or is unreadable. | Fix the path, or relink the library item. |

Read the message, not just the code: it names the codec and, for
`DECODE_UNAVAILABLE`, the underlying reason. Never translate a refusal into
"the file is corrupt"; the app distinguishes unsupported from unreadable.

## Export choices and their real cost

| Destination | What it is | When it is the right answer |
|---|---|---|
| `.mp4` | H.264 and AAC, the broad-compatibility file. | Sharing, uploads, anything that must play everywhere. |
| `.webm` | VP9 and Opus. | Smaller files and web delivery; slower to encode. |
| `.mkv` | FFV1 lossless video with PCM audio. | Archival or a later re-encode; large files, and `--quality` is ignored. |

`export start` derives the container from the destination extension; `--profile`
must agree with it. `--quality quality` spends more encode time for a cleaner
picture; `--quality speed` is the quick draft. `--short-side` limits the output
resolution to that short side while preserving the aspect ratio; omit it to keep
the project canvas. A 4K canvas exported at `--short-side 1080` is a real
downscale, not a crop.

If the machine has no hardware encoder for the chosen profile the app falls back
to software and says so through the job's progress and error text; a slower
export is not a failure. Do not "fix" it by switching the profile silently.

## Missing pieces the user must install

Nothing is downloaded by an agent. When the user needs an optional component,
the app owns the install: Settings → Resources lists each verifyable download
with its source, version, licence, size and SHA-256, and only installs what the
user asks for. Point the user there with the exact component name and why it is
needed; do not fetch, unpack or run anything yourself, and never ask for a
credential.

For the packaging state (which runtimes are bundled) see
[workspace.md](workspace.md) and [troubleshooting.md](troubleshooting.md).

## Native 3D, matting and beat tools

The host owns model installation and inference; the desktop window and the
served web page are clients of the same host. Run model queries/installs as
host CLI actions, never by fetching files yourself.

- **Live 3D scenes**: `tools/or 3d scaffold --preset sunset-drive --output
  scenes/SCENE.or3d [--car-model PATH.glb]` writes the editable
  `or.scene3d/1` document. Author with structured verbs, not by guessing:
  `tools/or 3d object-list --file SCENE.or3d --json`, `object-add --id ID
  --kind KIND [--geometry JSON|PATH] [--material JSON|PATH] [--role TEXT]
  [--position X,Y,Z] [--rotation X,Y,Z] [--scale N|X,Y,Z] [--color R,G,B]
  [--parent ID] [--repeat-count N --repeat-step X,Y,Z]`, `object-update`,
  `object-remove`, `material-set`, `animation-set`, `environment-set`,
  `camera-set`. Build a fresh scene from `3d scaffold --preset empty --output
  SCENE.or3d --name NAME --duration-ms N --brief TEXT` (or the sunset-drive
  starter). An object may carry
  parametric `geometry` (`box` with bevel, `sphere`, `cylinder`, `cone`,
  `torus`, `capsule`, `lathe`, `extrude` with bevel, `loft`, `sweep`, `mesh`,
  `repeat`, `transform`, `boolean` union/difference/intersection, `subdivide`),
  a PBR `material` (base color, alpha/alpha_mode, metallic, roughness,
  emissive, double_sided, unlit, texture paths, normal_scale, uv_scale),
  `children` for a hierarchy, `role` for semantic components, `visible`,
  `repeat`, and optional `source` provenance. Use `boolean` operands wrapped in
  `transform` to place cutters/parts; failed booleans return a clear error and
  do not modify the source document.
  Directing and review: `tools/or 3d shot-add --file SCENE.or3d --id ID
  --title T --purpose TEXT --start-ms N --end-ms N --move
  static|tracking|dolly|orbit|crane|pan|tilt|close_up|wide --subject OBJECT_ID
  [--focus ID,ID] [--space subject|world] [--offset X,Y,Z] [--offset-end X,Y,Z]
  [--target-offset X,Y,Z] [--radius N --height N --angle-start DEG --angle-end
  DEG] [--position X,Y,Z] [--target-height-start N --target-height-end N]
  [--fov N] [--sample-ms N] [--brief TEXT] --json` stores the shot and expands
  its camera move into keyframes; `shot-update` with the same id/flags revises
  an existing shot in place while keeping its neighbours' cuts; `shot-list`
  inspects the plan/cuts;
  `preview-sheet` renders storyboard frames and a labelled contact sheet;
  `review` renders previews and reports exposure/contrast, focus framing,
  coverage, motion and cut continuity plus optional manifest validation. Read
  `docs/cinematic-scene.md` for the full workflow and thresholds; a successful
  render alone is not proof of quality.
  Component manifests: write `or.component-manifest/1` JSON describing required
  parts (matcher by id wildcard/role/kind/geometry, min/max count, required vs
  aesthetic, parent/within requirement, size/center/ratio/span bounds and
  material/texture checks), then run `tools/or 3d manifest-validate --file
  SCENE.or3d --manifest M.json --json`. It returns `ok`, per-requirement matches
  and structured errors/warnings (`TOO_FEW`, `TOO_MANY`, `WRONG_PARENT`,
  `SIZE_BELOW_MIN`, `SIZE_RATIO_OUT_OF_RANGE`, `SPAN_OUT_OF_RANGE`,
  `MATERIAL_MISSING`, etc.). Re-run after fixing parts; compare edits with
  `tools/or 3d diff --before OLD.or3d --after NEW.or3d --json`.
  Import existing models with `tools/or 3d import --file SCENE.or3d (--model
  PATH | --url URL | --asset NAME) [--id ID] [--parent ID] [--position X,Y,Z]
  [--rotation X,Y,Z] [--scale N|X,Y,Z] [--scene-index N] [--author TEXT]
  [--license TEXT] [--source-url URL] [--attribution TEXT]` — it copies the
  model and its external dependencies beside the scene and rewrites paths.
  `--asset NAME` reuses a model already in the user asset library and records
  provenance on the object's `source` metadata. Format matrix: glb/gltf
  (hierarchy, TRS + morph-weight animation, linear-blend skinning, morph
  targets, sparse accessors, two UV sets, tangents, `KHR_texture_transform`, PBR
  materials/textures including external/data, alpha modes, doubleSided, vertex
  colours, triangle/strip/fan points/lines), obj+mtl (materials, textures,
  smoothing groups, line/point primitives), stl, ply (faces, vertex colours,
  point clouds); fbx uses the optional Blender converter (`OR_BLENDER` or
  Blender on PATH; Blender runs with `--factory-startup --disable-autoexec`,
  output GLB cached, source kept); usd/usda/usdz use the built-in text USDA
  importer (Xform/Scope/Mesh/Material/UsdPreviewSurface, transforms, faces,
  UVs/normals, diffuse/normal/emissive textures). Limits reported explicitly:
  Draco/meshopt, binary USDC crates, compressed or USDC-only USDZ, USD variants
  and time samples, and Alembic unless the installed Blender has its Alembic
  importer; missing textures/buffers/models/extensions are reported by
  `inspect-model` and `validate`, never silently dropped.
  Check before judging: `tools/or 3d validate --file SCENE.or3d --json` must
  report `complete: true` and no `dependency_issues`; `inspect-model --model
  PATH --json` reports format, bounds, counts, animation, converter and
  warnings. Render real frames with `tools/or 3d preview --file SCENE.or3d --out
  preview.png [--time-ms N] [--camera X,Y,Z --target X,Y,Z --fov N]` and check
  several angles with `tools/or 3d render-views --file SCENE.or3d --out-dir DIR
  [--views front,back,left,right,top,bottom,iso]`; inspect the PNGs when the
  model has image input, and state honestly when it does not. Limits are
  generous safety bounds: 8 MiB scene JSON, 4096 objects, 1024 camera keyframes,
  32 nesting levels, 10 000 repeats, 1 M vertices / 3 M indices per mesh and
  512 MiB per model file.
  Add a live scene clip with `tools/or 3d add --attach project.json --file
  SCENE.or3d` or update an existing linked scene with `tools/or 3d update
  --attach project.json --id MEDIA_ID --file SCENE.or3d`. The scene stays
  editable in the project (source document + bundled models/dependencies/
  textures in the authoring bundle); preview and export use the same native
  wgpu renderer with GPU instancing, frustum culling and distance LOD. The
  desktop/web 3D panel **Scene** tab exposes hierarchy selection, add/child/
  duplicate/delete/group, transforms, geometry/material/camera/environment and
  multi-angle preview for both authored and Assistant-created objects. Do not
  pre-render a video outside OR and add it in place of the live scene.
- **Background removal / alpha matting**: `tools/or matte models` lists the
  model store and installed state; a model is installed into the host store
  with `tools/or matte install --model u2netp|isnet-general --file PATH.onnx`
  and verified by SHA-256; ask the user for a missing model rather than fetching
  it yourself. Apply it to a
  video/image clip with `tools/or timeline set-clip-visual --clip CLIP
  --background-removal u2netp|isnet-general [--bg-edge-shift N] [--bg-feather N]`
  (`--background-removal none` clears it). This is genuine alpha matting:
  do not substitute a chroma key or feathered mask and call it background
  removal.
- **Beat detection**: `tools/or beats models` reports the Beat This! small0
  model; install with `tools/or beats install --file PATH.onnx`. Analyse the
  real track with `tools/or beats analyze --source PATH [--detector
  beat-this|bananav] [--sensitivity N]` and write ordinary timeline markers
  with `tools/or timeline detect-beats --attach project.json --media MEDIA_ID
  [--detector beat-this|bananav] [--min-confidence N] [--offset NUM/DEN]
  [--markers true|false]`. Beat This! is the default (model beats/downbeats);
  BananaV flux is an honestly labelled comparison algorithm. Use the markers
  for beat-synced cuts/transitions.

## Reporting limits honestly

- "Imported and playable on this machine" is a claim you have evidence for.
- "Supports AV1" is a claim you do not have evidence for unless the add
  succeeded on the machine in front of you.
- "Should work on Windows" is not a result. Say what was measured and what was
  not.

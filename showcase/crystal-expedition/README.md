# OR — Crystal Expedition (Cinematic Scene Authoring Showcase)

A 30-second, 1920×1080, 30 fps native 3D film produced end-to-end from a
natural-language brief using OR's existing 3D core/renderer plus the new shot
direction, storyboard preview and continuity review workflow. The scene is one
live `or.scene3d/1` document stored in `crystal-expedition.orproj`; it is not a
baked replacement, and every object, animation, camera keyframe, light keyframe
and shot can be reopened and edited.

## Deliverables

| Component | Path |
|---|---|
| Editable project / Authoring Bundle | `crystal-expedition.orproj` |
| Final video, exact 30.000 s (video stream H.264, no audio) | `crystal-expedition.mp4` |
| Raw OR export with silent AAC track (30.016 s container) | `crystal-expedition.or-export.mp4` |
| Authoring source, brief, shot plan, generator, manifest, credits | `sources/` |
| Iteration previews / contact sheets / review JSON | `previews/iteration1..3`, `previews/final/` |
| Contact sheet + frames extracted from final MP4 | `storyboard/final-contact-sheet.png`, `storyboard/final-frames/` |

`crystal-expedition.mp4` was encoded by OR's own export pipeline
(`libx264`, 900 frames, 1920×1080, 30 fps); the silent AAC priming padding was
removed by a lossless container remux so the delivered container is exactly
30.000000 s.

## Brief (stored in `scene.brief`)

> Một đoạn phim điện ảnh 3D 30 giây: trên hành tinh đỏ lúc hoàng hôn, robot thám
> hiểm nhỏ tiến qua thung lũng đá tới một tinh thể năng lượng cổ; nó dừng lại,
> đưa cánh tay chạm vào tinh thể, tinh thể thức giấc bùng sáng, các mảnh tinh
> thể trồi lên khi màn đêm buông xuống và ánh sáng xanh hắt lên cả thung lũng.
> Cần nhiều góc quay điện ảnh: establishing tilt, low tracking, close dolly,
> orbit, close-up, crane reveal, wide final; ánh sáng chuyển từ hoàng hôn ấm
> sang chạng vạng xanh; nhịp phim liền mạch.

## Asset sourcing (real assets, recorded licences)

- **Moon Rock 01** and **Moon Rock 04** — CC0-1.0 models from Poly Haven,
  downloaded as glTF 1k with bin + diffuse/normal/ARM textures, imported into
  the scene with `or 3d import --model ... --author ... --license CC0-1.0
  --source-url ... --attribution ...`. Dependencies were copied beside the
  scene and packaged in the project Authoring Bundle. Geometry, materials and
  textures are unchanged; objects were scaled/placed and tagged
  `environment_rock`.
  - https://polyhaven.com/a/moon_rock_01 — Greg Zaal, Rico Cilliers, Jenelle van Heerden, Dario Barresi
  - https://polyhaven.com/a/moon_rock_04 — Greg Zaal, Rico Cilliers, Jenelle van Heerden
- **Assistant-authored assets**: exploration rover (lofted/primitive body, four
  spinning wheels with rims and markers, fenders, lights, mast/head/lens,
  articulated shoulder→elbow→wrist→hand arm), crystal formation (core, spikes,
  rising shards, glow shells, ground light pool, pedestal), red-canyon
  environment (ground, curved dust path, layered mesas, merged rock scatter,
  dunes, far mountains, star field, planet).
- **Audio**: the delivered film is silent. OR's built-in MIT SFX library
  (`or-sfx-riser`, `or-sfx-chime`, etc.) is available and was tested, but
  timeline audio is currently reported as external media by the Authoring
  Bundle (see Limits), so it was not added to keep the project fully portable.

## Scene and animation

- 30 seconds, **7 directed shots** tiled 0–30 s:
  `establish` (tilt) → `rover_track` (tracking) → `rover_close` (dolly) →
  `crystal_orbit` (orbit) → `reach_close` (close-up) → `ignite_crane` (crane) →
  `twilight_wide` (wide). Camera moves are expanded into ordinary camera
  keyframes by `or 3d shot-add`; each cut is a hard cut at a duplicate camera
  timestamp. Brief, shot titles/purposes/focus/motion live in the scene document.
- Rover follows a Bezier path from (-9.4, 10.2) to (-0.98, 0.60), arriving at
  12.8 s facing the crystal; wheels spin by arc length / 0.26 m; head scans while
  driving then looks up; the camera-facing arm lifts, extends, touches the
  crystal at ~19.5–20.4 s and relaxes slightly while the glow blooms.
- Crystal core/spikes rotate slowly; glow shells and ground light pool scale up
  from 19.6–22.6 s; six shards rise from the ground 19.8–22.4 s.
- Environment keyframes evolve sun elevation 23° → 16° → 10.6° → 6.2° → 2.4° →
  −1° → −2.1°, sun intensity 4.8 → 0.25, exposure 1.02 → 1.40, sky/fog/ground
  from warm sunset to blue-hour night; stars fade in 19.5–24 s.

## Workflow actually executed

1. Audited existing 3D core/CLI/renderer and added the missing direction/QC path:
   - `or_core::scene3d_direction`: shot/brief schema, world-space animated
     subject poses, projection, camera movement expansion, shot camera metrics.
   - CLI: `or 3d shot-add`, `shot-list`, `preview-sheet`, `review`; scene JSON
     `brief` + `shots`; review/contact-sheet image helpers in `or_render`.
2. Wrote `sources/generate_scene.py` (base scene, environment keyframes,
   rover/crystal animations) and `sources/build_scene.sh` (regeneration using
   real CLI steps: base scene → two `or 3d import`s with licence/source →
   `or 3d object-update --role` → seven `or 3d shot-add` calls with `--brief`).
3. Rendered `or 3d preview-sheet --samples 3` (21 frames per iteration) and ran
   `or 3d review --manifest sources/manifest.json`, inspected the PNGs visually,
   then fixed and repeated (see `sources/shot_plan.md`):
   - **Iteration 1:** manifest checked material on the wrong group; dolly camera
     entered the crystal; reach close-up was dominated by a clipped white crystal
     and hid the arm; crane/wide ended dark and far.
   - **Iteration 2:** manifest fixed; crystal emissive reduced to cyan facets;
     night lighting brightened; shots reframed. Review 0 errors, 2
     `FOCUS_TOO_SMALL` warnings. Visual review showed arm still on the far side
     and rover too far to reach the crystal.
   - **Iteration 3 (final):** arm moved to camera-facing side and re-aimed;
     pedestal/stop point tightened so the hand reaches the crystal; dolly/reach/
     crane/wide/establish refined. `or 3d review` → `ok: true`, 0 errors,
     0 warnings. `previews/final/contact-sheet.png` and frames extracted from the
     encoded MP4 were inspected.
4. Added the scene to the project as live 3D media and inserted a 30 s clip on
   V1; recorded Agent Context (brief, shot plan, assets/licence, review process).
5. Exported through OR's headless host (`session serve` + `export start`,
   `mp4`, `quality`, `libx264`), verified `ffprobe` (1920×1080, 30 fps, 900
   frames, 30.000 s) and extracted final frames from the encoded video.

## Verification results

- `or 3d review --manifest sources/manifest.json` (final): `ok: true`, 0 errors,
  0 warnings; 7 shots, 6 cuts. Continuity: max focus-object jump across cuts
  3.2 mm; cut sun-angle delta 0.0–0.02°; camera cut deltas recorded per boundary.
  Per-shot mean preview luma 0.131–0.408, luma std 0.141–0.287; all declared
  focus objects in frame.
- Component manifest: all 10 requirements satisfied (crystal, core with emissive
  material, 2 glow shells, rover, body, 4 wheels, hand, 2+ environment rocks,
  ground, stars).
- `or 3d validate`: complete, no dependency issues; 81 objects, 70 meshes,
  35,623 triangles (imported rocks add 26,304: 18,668 + 7,636), 5 textured
  meshes, textures present.
- `or project validate`: OK, canvas 1920×1080, 30 fps, duration 30 s, no missing
  media; `project bundle verify`: `integrity_ok=true`,
  `portable_complete=true`, 11 sources (scene3d document, 2 glTF models,
  2 bin + 6 textures, ...), 0 missing dependencies, 0 external media.
- `ffprobe crystal-expedition.mp4`: h264 1920×1080, 30/1 fps, 900 frames,
  video/full duration 30.000000 s; `crystal-expedition.or-export.mp4` retains
  the raw OR export with silent AAC.
- Tests: `or_core` scene3d/direction/manifest tests 21 pass; `or_render`
  scene3d_review tests 2 pass; CLI `scene3d_workflow` tests 4 pass (including
  the new shot-add/list/preview-sheet/review end-to-end lane).

## Evaluation against the brief

- **Blue/robot design:** the rover is an authored, proportioned multi-part
  character with body, lights, mast/head/lens, antenna, four wheel assemblies
  and an articulated arm; it reads clearly in every shot.
- **Imported asset:** both CC0 Poly Haven rocks retain their real geometry,
  textures and materials; visible in the canyon frames; source/licence recorded
  on the objects and in credits.
- **Environment:** layered mesas, rock scatter, dunes, distant mountains, dust
  path, star field and planet form a coherent red canyon and later blue-hour
  night; lighting is real directional/ambient/sky/exposure keyframe animation.
- **Animation/blocking:** rover path, wheel rotation, head scan/look, arm
  reach/touch, crystal rotation/glow/shards and star fade are synchronized with
  the shot plan; continuity review reports no teleports and millimetre-scale
  cut object deltas.
- **Story/shots:** 7 distinct cinematic moves with intentional framing and
  pacing; both robot and crystal are readable in their shots; cuts are clean.
- **Self-evaluation:** real preview frames were rendered and inspected each
  iteration; the review command measured framing/exposure/continuity rather than
  trusting command exit codes; known visual defects from iteration 1/2 were
  fixed in the scene/camera and re-checked.
- **Project/editability:** `.orproj` holds the live scene source, brief, shots,
  models/dependencies/textures and Agent Context; it can be reopened, extracted
  and edited by object/camera/JSON in OR.

## Reopen / edit / regenerate

```bash
# inspect and validate
or project summary --file showcase/crystal-expedition/crystal-expedition.orproj --json
or project context --file showcase/crystal-expedition/crystal-expedition.orproj --json
or project bundle verify --file showcase/crystal-expedition/crystal-expedition.orproj --json

# review shots / scene via CLI
or 3d shot-list --file showcase/crystal-expedition/sources/scene.or3d --json
or 3d preview --file showcase/crystal-expedition/sources/scene.or3d --out /tmp/frame.png --time-ms 20000 --json
or 3d review --file showcase/crystal-expedition/sources/scene.or3d --manifest showcase/crystal-expedition/sources/manifest.json --width 480 --height 270 --json

# rebuild base scene + imports + directed shots
bash showcase/crystal-expedition/sources/build_scene.sh

# export again (headless host)
or session serve --file showcase/crystal-expedition/crystal-expedition.orproj --descriptor /tmp/c.json --json &
or export start --attach /tmp/c.json --destination "$PWD/showcase/crystal-expedition/crystal-expedition.mp4" --profile mp4 --quality quality --encoder libx264 --json
```

In the desktop/web **3D → Scene** panel, open the scene media to edit
individual objects, materials, environment, camera keyframes and raw JSON; the
timeline clip re-renders from the same live scene.

## Honest limits / remaining gaps

- Visual style is OR's low-poly stylized renderer, not photoreal; there is no
  motion blur, depth-of-field or post-process bloom (the crystal glow is real
  emissive geometry plus translucent glow shells). Lighting has one directional
  sun/ambient model, so the crystal's local illumination is approximated by
  global ambient/ground/sky colour shifts.
- The film is silent: timeline audio assets are currently reported as external
  media by the Authoring Bundle, so adding the built-in SFX would make
  `portable_complete` false. Bundling project-relative audio media remains a
  platform gap.
- The robot arm/crystal contact is keyframed visually (hand ends within the
  glow at the crystal surface); there is no physics/IK or collision solver.
- `or 3d review` is a deterministic guard for framing/exposure/coverage/motion/
  lighting continuity; it is not an aesthetic judge. The contact sheet and final
  frames were inspected by the Assistant.
- `shot-add` appends shots in time order; editing an existing shot is done by
  editing the scene/camera keys or regenerating the scene, not by an overlapping
  second `shot-add`. `pan` and `tilt` are supported and tested; this film uses
  tilt, tracking, dolly, orbit, close-up, crane and wide.
- Audio/SFX library source and model lighting use OR's existing paths; no
  modeling features were added for this brief.

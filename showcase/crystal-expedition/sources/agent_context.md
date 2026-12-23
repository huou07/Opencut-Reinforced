# Agent Context — Crystal Expedition

## Brief / film
30-second native 3D short: on a red canyon planet at dusk a small exploration rover crosses the valley to an ancient energy crystal, stops, extends an articulated arm and touches it. The crystal wakes, shards rise, the sky turns to blue twilight and the glowing crystal lights the valley. Camera plan: establishing tilt → low tracking → close dolly → orbit → close-up touch → crane reveal → wide blue-hour hold.

## Scene structure (`sources/scene.or3d`, also the live scene media in the project)
- `environment` group: ground, Bezier dust path, layered mesas, merged rock scatter, dunes, far mountains, crystal pedestal.
- `rock_moon_01`, `rock_moon_04`: CC0 Poly Haven glTF rocks imported with textures/bin/author/license/source metadata; geometry unchanged, scaled/placed and role `environment_rock`.
- `crystal`: group with `crystal_core` emissive bipyramid and four static spikes; animated slow Y rotation. Separate `crystal_glow_inner/outer`, `crystal_light_pool`, and six `crystal_shard_*` objects rise/scale in at activation.
- `rover`: group with keyframed position/yaw along a Bezier path; four spinning wheels with rims and asymmetrical markers; `rover_body` group with hull/deck/fenders/lights, articulated neck/head with lens/antenna, and a shoulder→elbow→wrist→hand arm on the camera-facing side. Arm/head/body keyframes block scanning, braking, reaching and awe.
- `stars` (fade in as night falls) and `planet` for sky depth.
- Environment keyframes animate sun direction/colour/intensity, ambient, sky, ground, fog and exposure from golden hour to blue-hour night.
- Brief and seven ordered shots (titles, purposes, focus ids, camera movement) live in the scene document; camera keyframes are ordinary Scene3D camera keys with hard cuts.

## Assets / licence
- Moon Rock 01 and Moon Rock 04 from Poly Haven (CC0-1.0), authors Greg Zaal, Rico Cilliers, Jenelle van Heerden, Dario Barresi; URLs/attribution in `sources/credits.json` and each object's `source` metadata.
- Rover, crystal, canyon meshes, lighting, animation, cameras and manifest authored for this project.
- Audio: silent picture. OR's built-in MIT sound-effect library is available, but timeline audio is external media in the current authoring bundle, so it is not added here.

## Workflow / verification
`sources/generate_scene.py` + `sources/build_scene.sh` recreate the base scene, import both CC0 rocks via `or 3d import`, and add all seven shots via `or 3d shot-add` with `--brief`. `or 3d preview-sheet` rendered 21 start/mid/end frames per iteration; `or 3d review --manifest sources/manifest.json` returned `ok:true`, 0 errors, 0 warnings on iteration 3 (previews/final/review.json). Continuity cuts: max focus-object jump 3.2 mm, sun angle delta 0.0–0.02°, camera cuts reported per boundary. Rendered final video is `crystal-expedition.mp4` (1920×1080, 30 fps, 30 s).

## Re-open / edit
Open `crystal-expedition.orproj` in OR; the live scene clip is 30 s on V1. Use the **3D → Scene** panel or `or 3d object-update/material-set/camera-set` to edit individual objects/parts/camera; `or 3d shot-list` and `previews/final/contact-sheet.png` show the directed plan. Models, dependencies, textures, scene source and review agent context are inside the `.orproj`; no temporary paths are required.

# Agent Context — OR 60s Racing Showcase

## What this project is
A 60-second, 1920×1080, 30 fps native 3D racing film built with OR's own `or.scene3d/1` renderer. It is a single live 3D scene clip on the timeline, not a baked replacement: every shot, car, wheel, light change and stickman pose can be re-edited in the scene source and re-exported.

## Scene structure
- `environment` — ground, run-off, distant mountains/hills, pine forest, grandstands, roofs and seats.
- `track` — 1705.6 m procedural asphalt ribbon (straights, sweepers, hairpin, S-curves, final straight), lane lines, dashed centre line, gravel, barriers, rails, sponsor boards, start/finish checkered lines.
- `start_area` — start gantry with pillars, beam, banner, stripes and start lights.
- `finish_area` — finish gantry with checkered banner and green lights, plus the red spectator podium at the finish line.
- `car_blue` ("Blue Comet GT") — Assistant-authored parametric/custom-mesh car: lofted body, dark glass canopy, roof/pillars, fenders, splitter, side skirts, wing, mirrors, grille, headlights, taillights, exhausts; four wheels with steer/spin groups, dark barrels, five-spoke rims and bright valve markers. Root translation/yaw, chassis roll/pitch, wheel spin and front steering are keyframed.
- `car_yellow` ("Lampião 32") — imported CC0 rally coupe (Kayque Rotondo), geometry/hierarchy/materials/textures preserved; flat shadow helper removed; wheel rotation/steering animation channels added to the derived GLB (original untouched in project sources).
- `stickman` — articulated 17-joint hierarchy (pelvis, chest, neck, head, shoulders, elbows, wrists, hips, knees, ankles) with capsule limbs and sphere head/hands; idle → cheer → jump → run cycle with arms raised, facing the track/finish camera.

## Timing / lighting
- Duration exactly 60 000 ms. Both cars cross the finish line at 54.5 s dead heat.
- Environment keyframes at 0/15/30/45/54/60 s animate sun direction, sun colour/intensity, ambient, sky top/horizon, ground, fog and exposure from clear morning through high mid-day to warm sunset.
- Camera has 333 keyframes across 13 shots with hard cuts at duplicate timestamps, no object teleports.

## Source / licence
- Imported car: Lampião 32, Rally Cars Low Poly 3D Models by Kayque Rotondo, CC0-1.0; repository/source/attribution recorded in `sources/credits.json` and on the `car_yellow` object's `source` metadata.
- Blue car, track, environment, stickman and all animations: authored for this project.
- Audio: none (silent picture).

## Regeneration
`sources/generate_showcase.py` writes `sources/racing60.or3d`, `sources/racing60.manifest.json` and derived `sources/rally_coupe_lampiao.glb` from the preserved original GLB.

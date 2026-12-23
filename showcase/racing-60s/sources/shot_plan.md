# 60-Second Racing Showcase — Shot Plan

Scene source: `racing60.or3d` (or.scene3d/1, 1920×1080, 30 fps, 60 000 ms).
All camera changes are native camera keyframes in the scene; all car, wheel, lighting and stickman motion is native scene3d keyframed animation (no post filter, no baked replacement).

| Time | Shot | Camera / action |
|---|---|---|
| 0–7 s | Aerial establishing | High rear-quarter crane over the start straight; two cars on the grid under the start gantry, morning sun. |
| 7–13 s | Low launch | Low trackside camera beside the blue car; both cars launch, wheels spin up and front wheels steer onto the road. |
| 13–19 s | Chase | Behind/above chase camera through the first sweepers; cars race side by side. |
| 19–25 s | Side tracking | Low side tracking outside the left barrier through the S-curves; weight transfer and wheel rotation visible. |
| 25–31 s | Aerial mid-day | Crane/aerial over the middle section; sun climbs, shadows shorten, scenery reveals depth. |
| 31–37 s | Orbit | Camera orbits the pair through the fast chicane at mid-day. |
| 37–41 s | Wheel close-up | Low close tracking shot on the blue car's front-left wheel (five-spoke rim + marker) while the yellow import runs alongside. |
| 41–44 s | Body side | Side tracking at speed; both liveries/materials readable. |
| 44–47 s | Front hero | Front tracking shot ahead of both cars; headlights and glass, warm light beginning. |
| 47–50 s | Sunset side | Low side tracking on the final straight; sun drops, long warm shadows. |
| 50–53 s | Finish approach | Chase/side approach revealing finish gantry and the waiting stickman. |
| 53–54.9 s | Finish crossing | Front tracking across the checkered line; both cars reach `finish_s` at exactly 54.5 s (dead heat); stickman jumps and waves on the podium. |
| 54.9–60 s | Victory wide | Wide centre-road camera: finish gantry, braking cars stopped past the line, and the articulated stickman running back and forth, waving both arms. |

## Timing / physics
- Track centreline length 1705.6 m; finish line at s=1585.6 m, with 120 m run-off.
- Speed profile from curvature limits (`v_top=42 m/s`, lateral 8.5 m/s², accel 7, brake 11) scaled to cross the finish at 54.5 s; both cars share the same base profile plus a ±3.2 m racing delta that returns to zero with zero slope at the finish, so both centres cross `finish_s` at exactly 54.500 s and then brake together.
- Blue wheel spin = travelled distance / 0.32 m radius; front steer = atan(2.70 m wheelbase × path curvature).
- Imported yellow wheel spin = travelled distance / 0.30 m; front steer = atan(2.42 m × curvature), encoded as a GLB animation on the model's `Wheel_FL/FR/RL/RR` nodes.
- Stickman: 17 animated joint groups (root, pelvis, chest, neck, head, shoulders, elbows, wrists, hips, knees, ankles); idle until ~48.5 s, cheer ramp 48.5–50.5 s, overhead waving + bounce/jumps from 51 s, running back/forth 56–60 s with stride phase integrated from travel distance.

# The Last Lantern — 24 s cinematic 3D harbor short

A complete Assistant-directed 3D scene produced with OR's existing scene3d, media, timeline and export tools: natural-language brief → asset sourcing → scene composition → 7 directed shots → preview/review → lighting/animation iteration → audio mix → portable `.orproj` → final video.

## Deliverables

- `last-lantern.orproj` — editable project (schema 21), 1920×1080 @ 30 fps, 24 s; scene3d media with brief and shot plan; 1 video track + 3 audio tracks (11 clips: 1 scene + 10 audio); project-owned audio and imported lantern model/dependencies inside the Authoring Bundle.
- `last-lantern.mp4` — final OR export from a **copied portable project**, h264 High 1920×1080 30/1 fps, 720 frames, **24.000 s**; AAC LC stereo 48 kHz, **24.000 s**; 27.0 MB.
- `sources/` — `brief.txt`, `storyboard.md`, `credits.json`, `assistant-log.md`, `scene.or3d`, per-object Assistant-authored `specs/*.json`, generated `audio/*.wav`, `audio/sfx/*.wav`, imported `imports/lantern_01/` and `audio/audio-verification.json`, `shot-list.json`.
- `previews/` — iterations 1–5 (real 480×270 preview frames, contact sheets, review JSON) and `previews/final/` (640×360 storyboard + review).
- `storyboard/` — `final-contact-sheet.png`, `final-frames/` (preview), `mp4-contact-sheet.png`, `mp4-frames/` (frames extracted from the encoded MP4), full-size encoded frames at 10.5 s and 23.5 s.

## What the Assistant did (no scene generator)

All scene composition, camera direction, animation and timeline work was done by the Assistant through OR's CLI verbs (`or 3d scaffold --preset empty`, `object-add/update/remove`, `import`, `animation-set`, `environment-set`, `shot-add`, `shot-update`, `preview-sheet`, `review`, `or project`, `or media`, `or timeline`, `or export`). Individual object groups were authored as JSON specs and added one by one; there is no script that constructs the scene. Full command/observation history is in `sources/assistant-log.md`.

- **Shots (7, 24 s, no gaps):** establishing tilt (`harbor_tilt`), low side tracking (`boat_track`), dolly close-up (`lantern_dolly`), orbit (`beacon_orbit`), crane arrival (`arrival_crane`), pan (`keeper_pan`), wide final (`night_wide`).
- **Authored scene:** sea + 7 drifting wave strips, shoreline/hills/houses with warm windows, lighthouse on rock islet (lathe tower, red bands, gallery, glass lamp room, roof, sleeping→awake lamp core/halo and sweeping double beam), wooden pier (deck, head, repeat seams/posts, corner posts, mooring post, lamp with delayed glow), ferry (hull ellipsoid/shell, bow post, timber deck, cabin, chimney, warm windows, mast/flag, bow lamp, wake) on a bobbing docking path, stars/moon reveal, and a 17-joint keeper hierarchy (pelvis, torso, neck, head, 2 shoulders/elbows/hands, 2 hips/knees/ankles) with walk, turn, lantern lift, idle and waving animations.
- **Environment animation:** 4 keyframes (0/10/16/24 s) moving sun direction/colour/intensity, sky top/horizon, ground, ambient, fog and exposure from warm sunset to blue-hour moonlight.
- **External asset:** Poly Haven **Lantern 01** (CC0-1.0, Rajil Jose Macatangay) — glTF 1k + bin + 3 textures, imported under `lantern_rig` on the keeper's hand; geometry/textures unchanged; transmission extension approximated by OR.
- **Audio:** original calm music bed generated with OR workspace `tools/music.mjs` (24 s, 44.1 kHz stereo, credited CC0), original harbor ambience synthesized locally with ffmpeg noise/tremolo filters (24 s, 48 kHz stereo, credited CC0), and OR built-in SFX (MIT: whoosh, chime, riser, impact) placed at cuts/lantern ignition/beacon build/dock/final cut with gain and fade automation.

## Self-review loop (real images)

| Iteration | Review | What visual inspection found / fixed |
|---|---|---|
| 1 | `ok=false`, 5 issues | Focus ids too small/out of frame; ferry bow was a detached red cone and cabin oversized; lantern arm raised out of the dolly frame and in front of face; halos too large/white; final wide clipped lighthouse; stars above frame. |
| 2 | `ok=true`, 2 warnings | Reshaped ferry hull/cabin/bow, retuned keeper arm/yaw, reduced halo size/alpha/warmth, moved stars/moon into frame, fixed focus ids and shots 3/6/7. Dolly end still cut the hat and glow covered the brass model. |
| 3 | `ok=true`, 0 issues | Moved lantern hold outward, pulled dolly back/raised aim, centered glow inside glass. Dolly end still grazed the hat; boat near left edge in final wide. |
| 4 | `ok=true`, 0 issues | Shrank glow core/halo to expose imported brass lantern; adjusted dolly end. Head/lantern both in frame. |
| 5 / final | `ok=true`, 0 errors, 0 warnings | Widened dolly end, increased orbit radius/height, shifted final wide left to include full boat and lighthouse. Checked full-size frames. |

Final metrics (`previews/final/review.json`): mean luma 0.175–0.371, luma std 0.130–0.257, no framing/coverage/motion/teleport/lighting-continuity issues. Review is a technical guard, not an aesthetic judge; the Assistant also inspected the previews and frames extracted from the final MP4.

## Verification

- **Project/bundle:** `or project validate` ok; `or project bundle verify` → `integrity_ok=true`, `portable_complete=true`, `external_media_count=0`, `missing_dependency_count=0`, 12 sources / 12 blobs. Raw `.orproj` stores audio as relative `project_file` refs (e.g. `media/<id>_harbor_theme.wav`), with author/licence/source URL/attribution on non-catalogue items and `asset_id` on built-in SFX.
- **Portability:** copied only `last-lantern.orproj` to a fresh folder; bundle verify was complete before opening; opening restored all 6 audio files + lantern model/bin/3 textures; validate ok, all 4 tracks/11 clips present. `or project source extract` extracted all 12 sources; fixed the model-dependency collision so `sources/models/Lantern_01.bin` and `sources/models/textures/*` land beside `sources/models/lantern_01_1k.gltf` (glTF relative references intact). The final MP4 was exported from the portable copy.
- **Video (ffprobe):** h264 High 1920×1080, 30/1 fps, 720 frames, 24.000000 s; AAC LC stereo 48000 Hz, 24.000000 s, container 24.000000 s.
- **Audio analysis:** peak -6.6 dB, stereo mean -18.4 dB; per-second RMS non-silent across 0.5–23.5 s with deliberate fade-in/out; waveform cross-correlation against each SFX WAV matched expected start times with 0.00 ms lag (7 events) and 0.46 ms (last impact) — `sources/audio/audio-verification.json`.
- **Tests:** see final report; relevant or_core/or_cli/or_app_bridge tests were run and are passing (including new audio-portability, copied-project restore, blank-scaffold/animation/environment/shot-update tests).

## Desktop/web UI check

The local Linux release bundle was rebuilt with the new Rust bridge and CLI and restarted as the single OR app with `The Last Lantern` as the active tab. The desktop host answered project summary rev 35 saved/clean, 7 media items and timeline tracks `(video 1, audio 1, audio 1, audio 8)`. The embedded web surface on port 8737 reported the same active project (`/api/session`: name, path, project id, rev 35, saved). Playwright loaded the web UI: it showed “4 tracks · 11 clips”, “7 items”, the rendered 3D scene in the viewer, audio waveforms, and the audio/SFX clips on A1–A3, with no JS errors or failed HTTP responses (`storyboard/ui-web-check.png`).

## Limitations

- OR's scene3d renderer is stylized low-poly: no photoreal GI, motion blur, depth of field, bloom or particle systems; the lantern/beacon glow uses emissive geometry, halos and global environment changes, not dynamic point lights.
- The keeper is a keyframed articulated hierarchy (no IK/foot-lock or physics); walking feet are approximate by design.
- Lantern 01's `KHR_materials_transmission` is approximated/ignored by OR's material path.
- Music is intentionally quiet procedurally synthesized tone (boosted +8 dB on the timeline); ambience is synthesized noise, not a field recording.
- The final video was exported from the portable copy; the original `.orproj` remains at `showcase/last-lantern/last-lantern.orproj` (the copy lives only in scratch for the portability check). No push/PR/tag/release was done.

# The Last Lantern — storyboard and audio cues

24.0 s, 1920×1080, 30 fps, 720 frames. Scene source: `scene.or3d`.

| # | Shot id | Time | Move | Focus | Story / picture |
|---|---|---|---|---|---|
| 1 | `harbor_tilt` | 0.0–3.5 s | tilt | `lighthouse_tower`, `boat` | Establish the harbor at sunset; the ferry approaches from the left, pier and keeper in the middle, lighthouse on its rock at right. Camera tilts up from the waterline to the tower. |
| 2 | `boat_track` | 3.5–8.0 s | tracking | `boat` | Low side tracking alongside the ferry as it crosses the harbor, warm cabin windows and bow light against the cooling sky. |
| 3 | `lantern_dolly` | 8.0–12.0 s | dolly | `keeper`, `lantern_model` | The keeper stops on the pier, lifts the brass hurricane lantern (Poly Haven Lantern 01) and lights it; camera pushes in, warm glow appears at 9.2–9.7 s. |
| 4 | `beacon_orbit` | 12.0–15.5 s | orbit | `lighthouse_tower` | Orbit around the lighthouse as dusk deepens; the lamp core and double beam wake at 10.8–12.8 s and sweep across the sky. |
| 5 | `arrival_crane` | 15.5–19.5 s | crane | `boat`, `keeper` | Crane up as the ferry noses into the pier head; the keeper walks to the edge, turns toward the boat and waves while holding the glowing lantern. The pier lamp turns on. |
| 6 | `keeper_pan` | 19.5–21.5 s | pan | `keeper`, `lantern_model` | Fixed left camera pans with the keeper at the pier edge, waving with the lantern and lighthouse behind. |
| 7 | `night_wide` | 21.5–24.0 s | wide | `lighthouse_tower`, `boat`, `keeper` | Blue-hour final: sweeping beam, moon and stars, warm harbor windows, docked ferry and the lantern at the pier edge. |

## Environment progression

| Time | Phase | Sky / sun | Intent |
|---|---|---|---|
| 0.0 s | Sunset | warm orange horizon, low sun from camera-left, amber fog | readable warm key on boat, pier and tower |
| 10.0 s | Dusk | rose/violet horizon, sun dropping, fog thickening | lantern glow and windows read stronger |
| 16.0 s | Deep dusk | violet/blue sky, dim cool directional light | lighthouse beam takes over |
| 24.0 s | Blue hour | deep navy sky, cool moonlight, blue fog | stars, moon, beam, lantern and windows against night |

## Audio cue sheet

Tracks: 1 video (scene3d 24 s) + 3 audio tracks (theme, ambience, SFX).

| Track / clip | Source | In | Level / fade | Cue |
|---|---|---|---|---|
| `harbor_theme.wav` (music) | self-authored with `tools/music.mjs` (calm, 62 bpm, 24 s, 44.1 kHz stereo) | 0–24 s | +8 dB, 1 s fade-in, 2 s fade-out | calm continuous music bed |
| `harbor_ambience.wav` (ambience) | self-authored with local ffmpeg noise/tremolo synthesis (48 kHz stereo) | 0–24 s | -2 dB, 1.5 s fade-in, 2 s fade-out | ocean/harbor bed |
| `or-sfx-whoosh` | OR built-in SFX catalogue (MIT) | 3.30, 7.80, 15.40, 19.40 s (0.6 s) | -12 dB | cut accents |
| `or-sfx-chime` | OR built-in SFX catalogue (MIT) | 9.50 s (1.0 s) | -8 dB | lantern ignites |
| `or-sfx-riser` | OR built-in SFX catalogue (MIT) | 11.40 s (1.4 s) | -10 dB | builds into lighthouse beacon reveal |
| `or-sfx-impact` | OR built-in SFX catalogue (MIT) | 17.70 s, 21.40 s (0.5 s) | -8 / -9 dB | ferry settles at pier; final cut |

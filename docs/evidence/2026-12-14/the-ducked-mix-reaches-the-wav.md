# The ducked mix reaches the WAV

Read this when you are changing ducking, the audio export path, or the CLI verbs
that build a mix; it measures a delivered file rather than a model.

## What was built

`or project create`, two audio tracks, and these clips, all through the shipped
CLI (`/tmp/audio-e2e.sh`, `/tmp/audio-e2e-control.sh`, `/tmp/audio-mix.sh`):

| Track | Clip | Timeline | Source |
|---|---|---|---|
| A1 | voice 1 | `0`–`1` s | `crates/or_media/tests/fixtures/long720_h264_aac.mp4` |
| A1 | voice 2 | `2`–`2.6` s | same source, its own audio |
| A2 | music | `0`–`3` s | `crates/or_media/tests/fixtures/cc0_music_excerpt.mp3` |

`or timeline duck-clip --track A2 --clip <music> --voice-track A1 --duck-db -12`
split the music clip into four pieces at the voice boundaries. The pieces carry a
frozen `settings.value.gain_millidecibels` — the ducked pieces read `-12000`, the
free pieces `0` — rather than a keyframe curve, which is what "ducking splits and
bakes the level" means in this tree.

## The measurement that isolates the duck

The voice clips were deleted after the duck, so the delivered file is the MUSIC
alone with the baked duck, and the same music was exported from a second project
with no duck as the control. Both exported to WAV with
`or export start --destination music.wav` against `or session serve`; both jobs
reported `succeeded`, and `ffprobe` reads `pcm_s16le`, 48 kHz, stereo, 3.000 s.

| Window | Control (no duck) | Ducked | Difference |
|---|---|---|---|
| `0.15`–`0.85` (voice 1) | `-15.4 dB` | `-27.4 dB` | **-12.0 dB** |
| `1.10`–`1.80` (gap) | `-16.9 dB` | `-16.9 dB` | **0.0 dB** |
| `2.10`–`2.50` (voice 2) | `-21.6 dB` | `-33.6 dB` | **-12.0 dB** |
| `2.65`–`2.95` (tail) | `-10.7 dB` | `-10.7 dB` | **0.0 dB** |

The duck depth asked for is the duck depth delivered, on exactly the windows the
voice occupied.

## The full mix

The same project with both voice clips kept and lifted `+9 dB`
(`or timeline set-clip-audio --gain-millidecibels 9000`), exported to `mix.wav`:

- `ffprobe`: `pcm_s16le`, 48 kHz, stereo, 3.000 s.
- `ffmpeg -af loudnorm`: **I `-13.18` LUFS**, **true peak `-3.60 dBTP`**,
  LRA `0.10` — headroom kept, no clipping.
- `volumedetect` per window: voice-bound `-15.0 dB` and `-15.0 dB`, the
  music-only gap `-16.9 dB`, the tail `-10.7 dB`. With the voice lifted, the
  speech sits ABOVE the ducked music in the windows it occupies, which is what a
  duck is for.

## Two gotchas this run paid for

- `--duck-db` is **whole decibels in `-40..-1`**, while the wire field and the
  saved clips are millidecibels: `--duck-db -12000` is refused with
  `--duck-db must be between -40 and -1`.
- A project with no sequence frame rate refuses export with
  `SEQUENCE_FRAME_RATE_REQUIRED`; `or timeline set-frame-rate --rate 30/1` first.
- The clip and track listings answer wrapped shapes
  (`.timeline_clip_page_v2.items[]`, `.timeline_tracks_v2[].track_id`) while
  `insert-clip`/`add-track` answer flat `clip_id`/`track_id`; a jq path written
  from the mutation's shape silently yields `null` for the listing.

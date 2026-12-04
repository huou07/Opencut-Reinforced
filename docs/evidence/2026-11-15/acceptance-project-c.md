# Acceptance project C — audio production, measured in the decoded file

Date: 2026-11-15. Revision before this round: `822d77bb`.
Scripts: `scripts/acceptance_audio.sh` (builds), `scripts/acceptance_audio_export.sh`
(one layout), `scripts/acceptance_audio_check.py` (measures).

## The timeline

330 s, 1280×720 / 30 fps, six audio tracks:

| Track | Content |
|---|---|
| A1 | cues at 0, 0.5, 2 (then head-trimmed to 2.1), 60 and 300 s |
| A2 | a cue at 31.9 s |
| A3 | a cue at 32.0 s |
| A4 | a cue at 32.1 s — the three overlap on purpose, which is what a single-track mixer cannot express |
| A5 | the music bed, 330 s, ducked under the voice track |

Cue 1 carries a 200 ms fade in and out; the cue at 60 s carries a +6 dB low shelf
and a 4:1 compressor with 3 dB of makeup; the bed is ducked 12 dB under the voice
track by `timeline duck-clip`, which cuts the bed at the true voice boundaries.

Every cue is a different tone (300–1000 Hz) and the bed is 180 Hz, so a misplaced
cue is audible *as a wrong frequency*, not merely as "something is there".

## What is measured

Eight cues at the eight positions a timeline-time/source-time confusion needs —
0, 0.5, 2, 31.9, 32.0, 32.1, 60, 300 s — plus the bed at nine points including
the far end. Each cue is compared against the bed's own level rather than against
silence, so "present" means "louder than the music by at least 6 dB".

Measured in the delivered file, both layouts:

| Cue | Time | MP4 | MKV | Bed at that point | Verdict |
|---|---|---|---|---|---|
| 300 Hz | 0.24 s | −26.06 dB | −26.07 dB | −33.24 dB | present |
| 400 Hz | 0.74 s | −24.09 | −24.05 | −33.24 | present |
| 500 Hz | 2.24 s (head-trimmed) | −24.00 | −24.05 | −33.24 | present |
| 600 Hz | 32.14 s | −19.14 | −19.14 | −33.24 | present |
| 700 Hz | 32.24 s | −19.43 | −19.42 | −33.24 | present |
| 800 Hz | 32.34 s | −20.61 | −20.61 | −33.24 | present |
| 900 Hz | 60.24 s (EQ + compressor) | −21.02 | −21.02 | −33.24 | present |
| 1000 Hz | 300.24 s | −24.06 | −24.05 | −33.24 | present |

The music bed reads −33.2 dB at 5, 12, 20, 45, 90, 150, 200, 280 and **320 s** —
continuous to the end of the timeline, not just where the first cue is.

Ducking is measured **in the bed's own band**: a 20 Hz band-pass at 180 Hz reads
−33.8 dB where no voice plays and **−45.0 dB under a cue**, a depth of 11.1 dB
(MP4) / 11.2 dB (MKV) for the 12 dB request. The gap between 12 and 11.2 is the
band-pass filter's passband loss and the cue's own spectrum, not drift in the
gain; the exact figure is asserted in `crates/or_app_bridge/src/preview.rs`.

## Proven able to fail

Moving one expected window to a time where nothing plays:

```
cue 900 Hz     at  75.00s  inside  -33.20 dB  bed  -33.20 dB  MISSING
RESULT: 1 audio claim(s) failed
```

## Four mistakes this page made, each recorded because the same shape recurs

1. **`ffmpeg -v quiet` silences `astats`.** The first measurement reported
   `-200 dB` for every window because the filter's own output was suppressed. A
   measurement tool that discards its measurement's output is the whole bug.
2. **`astats` prefixes its lines.** `RMS level dB:` arrives after the filter's
   instance banner (`[Parsed_astats_0 @ 0x…] RMS level dB: -33.20`), so a
   `startswith` check never matched.
3. **"Inside" compared against "the second before it" is wrong twice.** The first
   cue has no second before it, and in the 31.9/32.0/32.1 cluster the neighbour is
   another cue. The check now compares every cue against a fixed bed reference.
4. **`media list` and `timeline clips` are not in insertion order.** Picking
   `items[-1]` addressed the wrong clip twice — once styling the 300 s cue instead
   of the 60 s one, once trimming the wrong cue. Both lookups now search by the
   source or the start time they want, and the page says so because a reader
   copying this script would hit the same trap.

Also worth stating: a 40 s bed in a 330 s timeline left 290 s of silence, which
the check correctly called a failure — the builder was wrong, not the product.

## Limits

- The cues are pure tones. That makes placement and level legible; it does not
  measure intelligibility, phase or stereo image, which have their own lanes in
  `crates/or_audio`.
- Ducking is measured at one point. The split points are unit-tested
  (`apply_timeline_clip_duck` bisects at true voice boundaries).
- The project has no video, so A/V sync is acceptance project E.

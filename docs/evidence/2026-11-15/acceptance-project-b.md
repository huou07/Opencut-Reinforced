# Acceptance project B — cinematic editing, measured on the cut

Date: 2026-11-15. Revision `1cdb2777`.
Scripts: `scripts/acceptance_cinematic.sh` (builds), `scripts/acceptance_cinematic_measure.sh`
(one layout), `scripts/acceptance_cinematic_check.py` (measures).

## The sequence

1920×1080 / 30 fps, four cuts of 3 s, on two audio tracks:

| Element | What it exercises |
|---|---|
| Four shots, each with a moving block | cuts, and something to measure in every frame |
| Cross dissolve entering cut 2, **diagonal wipe** entering cut 3 | two transition families in one sequence |
| `--rate 2/1` on cut 2 | a speed change: 3 s of source on 1.5 s of timeline |
| `--frozen true` on cut 3 | one picture held across three seconds |
| Crop 800/800/500/500 + `--scale 1300` + offset on cut 4 | crop and push-in |
| Temperature + vignette + sharpen on cut 1; exposure −0.5 stop, contrast, vignette on cut 4 | a grade at both ends of the sequence |
| Ambience for the whole 12 s, two impacts, the ambience ducked −9 dB under the impact track, EQ and a compressor on the first impact | sound design |

## What it measures, and the numbers

| Claim | Measured |
|---|---|
| The sequence holds the four cuts that were placed | `cuts: 4 video clips` |
| The 2× clip is shorter than its source | `ramp: 3.00 s of source on 1.50 s of timeline` |
| The freeze holds one picture | `freeze: bytes identical at 6.6s and 8.5s` |
| The transition is neither end of itself | `transition: mean luma 45.7 -> 24.4 -> 46.5` |
| The push-in moved the picture | `last shot ink centroid: (316.0, 604.0)` — an off-centre block |
| The sound design is there | `audio: ambience -43.4 dB at 6 s, impact -23.4 dB at 3.2 s` |
| Both layouts drew the same cuts | four times sampled, mean luma within 6 |

## Proven able to fail

Rendering the same project with the freeze switched off:

```
FAIL: the frozen clip changed across 324500 byte(s)
RESULT: 1 cinematic claim(s) failed
```

## The mistake this page made

The first version sampled the freeze at **6.0 s**, which is inside the half-second
diagonal wipe entering that clip, and reported 4 085 634 changed bytes. The freeze
was working; the test was measuring a transition that is supposed to animate. Both
samples now sit at 6.6 s and 8.5 s, after the wipe has finished. **A tolerance is
not the fix for a badly chosen sample** — moving the sample is.

## Where it runs

| Host | Result | Transition luma |
|---|---|---|
| macOS M5 | PASS | 45.7 → 24.4 → 46.5 |
| Debian i5-13500T (VAAPI) | PASS | 44.8 → 24.4 → 45.5 |
| Windows Core 5 120U | not run — host unreachable | |

The 0.9 luma difference at the two ends is the two hardware H.264 encoders (VideoToolbox
against VAAPI) meeting the same grade; the midpoint is identical, which is what the
transition claim actually rests on.

## Limits

- This project cannot measure a **whip pan** or a **light leak**: those transitions
  do not exist yet (the matrix's transition row is PARTIAL for exactly this
  reason), so the sequence uses the two families that do.
- "Glow" is approximated by a grade rather than a real bloom pass; there is no
  glow effect in the closed set.
- Only two of the four cuts carry a grade, so the sequence proves a grade survives
  a cut rather than that every clip is graded identically.

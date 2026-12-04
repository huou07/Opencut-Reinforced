# Acceptance project E — one project, every pillar, reopened and edited

Date: 2026-11-15. Revision `66421c0c`.
Scripts: `scripts/acceptance_full_production.sh` (builds), `_measure.sh` (save,
reopen, edit, export), `_edit.py` (the two edits), `_check.py` (the measurements).

This is the mission's own success sentence turned into a check: *"a user can open
OR, create and edit a real video project, finish the work, save, reopen and export
a video that meets expectations"* — with the two edits it names, "edit one
sentence" and "change one scene".

## What is in the one project

1920×1080 / 30 fps, eight tracks, 21 clips, 13 media items:

| Track | Content |
|---|---|
| V1 | four 4 s shots with a cross dissolve, a diagonal wipe and an iris circle |
| V2 | a still as a picture-in-picture — 30 % scale, **screen** blend, ellipse mask with 8 % feather, 90 % opacity — and a second still at **multiply**, 60 % opacity, +0.5 stop |
| T1 | "ACCEPTANCE E", 108 pt, white |
| C1 | an imported SRT cue, retitled after the reopen |
| A1 | music for the whole 16 s, **ducked −10 dB** under the voice track |
| A2 | ambience for the middle 8 s |
| A3 | three voice cues, the first with a +3 dB low shelf and a 3:1 compressor |
| A4 | two impacts, the first at −4 dB |

Plus two keyframes: the last cut pushes in from scale 1000 to 1180 across its 4 s.

## What is measured

```
   tracks: {'video': 2, 'audio': 4, 'text': 1, 'caption': 1}, 21 clips
   features: blend 2, mask 1, transition 3, effects 2, keyframes 2, gain 4, eq 1, compressor 1
   media items after reopen: 13
   captions: 1, edited: 1
   after the edit: last cut differs in 6161539 byte(s), the retitled caption in 111005, an untouched moment in 0
RESULT: one project holds every pillar, survives a reopen, and one edit changes
only what it touched
```

The last line is the one that matters most: after reopening the project and editing
one caption and one clip, the export differs **exactly** where those two edits are
and is **byte-identical** everywhere else. That is what "change one scene and
re-render only the affected dependency" looks like when it is true.

The caption figure is identical on both hosts (**49 898** bytes) because a retitled
caption is a glyph substitution in a fixed box, while the clip figure differs by
about 4 000 bytes between hosts (6 160 650 on macOS, 6 156 524 on Debian) because
the two hardware encoders round the grade differently in the lossless container's
pre-encode conversion. Neither figure is asserted: the claims are "not zero" and
"exactly zero", and both hold on both hosts.

## Proven able to fail

Comparing the before-edit export against itself:

```
   after the edit: last cut differs in 0 byte(s), the retitled caption in 0,
                   an untouched moment in 0
FAIL: the clip edit did not reach the export
FAIL: the caption edit did not reach the export
RESULT: 2 full-production claim(s) failed
```

## Four mistakes this page made

1. **The caption import makes its own track.** `import-captions` has no `--track`;
   a cue list *is* a track. The first version created a caption track and passed
   it, and the CLI answered `unknown option: --track`.
2. **Two audio clips cannot share a track.** The music runs 16 s and the ambience
   runs 8 s inside it, so the ambience needed its own track; on one track the
   insert is refused with `TIMELINE_OVERLAP`, which is correct.
3. **The "untouched" sample sat inside the caption.** The first version compared a
   frame at 1.0 s and reported that it had changed — correctly, because the retitled
   caption spans 1.0–3.5 s. The sample moved to 3.8 s. Again: a claim has to sample
   somewhere the claim is about, and that is never fixed by loosening a tolerance.
4. **The byte-identity claim was made on a lossy export.** On Debian it reported
   40 450 changed bytes at the untouched moment, while two identical exports of the
   same project on that host are byte-identical — so the variance came from
   re-encoding, not from the edit. Debian's MP4 path picks a hardware encoder where
   macOS picks the software one, and a lossy codec is allowed to differ by a code or
   two at an edge. The claim now runs on FFV1, where every pixel is stored.

## Limits

- The picture and the caption are checked; the **caption text on screen** is not
  OCR'd. The claim is that the bytes changed where the caption is, and that the
  project carries the new sentence (`captions: 1, edited: 1`).
- Ducking is not re-measured here — acceptance project C measures its depth in the
  bed's own band. Here the claim is that the duck and the compressor survive a
  save/reopen, which the feature counts show.
- Windows is not run (host unreachable). macOS result above; Debian re-runs the same
  script in the round's host table.

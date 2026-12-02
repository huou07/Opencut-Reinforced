# A frame sequence that survives materialise

**Date:** 2026-12-02
**Question:** ADR 0026 says a Rive (or Lottie, or any companion) frame folder reaches a MotionScene as
a numbered SEQUENCE, not as one still. The selector had lane coverage. Had anyone carried a
sequence through the door an EXPORT uses — `or motion materialize` — and checked the encoded frames?

`motion render` draws one time; `materialize` writes the whole thing into a file. A sequence that
worked for one frame and always drew frame 0 for the rest would pass the first and fail the second.

## Driven through the shipped verbs

Six frames of known colour were written by hand (`frame-0000` = blue `00`, `frame-0001` = `28`, …,
`frame-0005` = `c8`), and a scene named them:

    "assets": [{ "asset_id": "seq", "path": "frames",
                 "frames": { "count": 6, "frame_rate_numerator": 30,
                             "frame_rate_denominator": 1,
                             "pattern": "frame-%04d.png" } }]
    "nodes":  [{ "node_id": "seq-node", "kind": "image", "asset_id": "seq", … }]

    or motion validate --file scene.json      → T is a valid MotionScene
    or motion materialize --attach s.json --scene scene.json \
        --output out.mp4 --frame-rate 30/1 --width 64 --height 36
      → succeeded: true, 1 695 bytes

## What the file holds

    ffprobe: codec_name=ffv1  width=64  height=36  nb_read_frames=6
    frame 0  6912 bytes  md5 9471e3503d  first 000000
    frame 2  6912 bytes  md5 bbb67bc3c5  first 00004f
    frame 5  6912 bytes  md5 3c1d8b3a82  first 0000c8

Three separate things hold at once: the file has **six** frames (the count the asset states), and
frames 0, 2 and 5 are **three different pictures**, and their first pixel is `00`, `4f`, `c8` — the
exact colour ramp the fixture wrote at those three indices. The selector is not merely "not
constant": it is reading the frame the time asks for.

The same three hashes come out of `or motion render --at 0/1`, `--at 2/30` and `--at 5/30`, so the
single-frame door and the export door agree.

## Two refusals on the way, both correct and both named

- `"path": "/tmp/rsq/frames"` → `MOTION_IMAGE_UNSAFE_PATH` / "the image path leaves the scene
  directory". A scene carries project-relative paths on purpose: an absolute one would make a render
  depend on this machine's layout.
- `--output out.mp4` → "`--output` must be an absolute destination path".

Neither cost more than a correction, because both said what was wrong.

## A Lottie file into the same door

The same scene format is what `or motion from-lottie` writes, so the import half was checked the
same way: a 64×36 Lottie drawing one rectangle filled `[0.1, 0.3, 0.8]` came through
`or motion from-lottie` (`validation_ok: true`, 623 bytes), and `or motion render --at 5/30` drew a
frame whose first pixel is `1a4dcc`.

`0.1 · 255 = 25.5 → 0x1a`, `0.3 · 255 = 76.5 → 0x4d`, `0.8 · 255 = 204 → 0xcc`. The colour a person
wrote in the Lottie file is the colour that reached the pixels, through two format conversions.

## What this does NOT claim

- **No companion was involved.** These frames were written by hand so the test would be about the
  sequence path rather than about Rive or Lottie. `docs/evidence/2026-12-02/a-rive-shot-that-reaches-
  the-file.md` walks the companion half; this walks the scene half.
- 64×36 at 6 frames is a fixture, not a stress test. Nothing here says how a 600-frame folder
  behaves under the materialiser's budget — `MAX_MOTION_SEQUENCE_PIXELS` bounds it and its refusal
  is lane-covered, but the timing is not measured.
- The audio stream in the file (`pcm_s16le`) is not asserted; it is whatever the materialiser writes
  for a silent scene.

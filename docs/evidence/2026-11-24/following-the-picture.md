# Following the picture: the tracker, and the three defects the first real run found

Date: 2026-11-24
Status: CONFIRMED, implemented, measured against real decoded video
Owner surface: `crates/or_track` (`luma`, `estimate`, `stabilise`, `analysis`),
`crates/or_app_bridge/src/api/project_tracking.rs`,
`crates/or_cli/src/commands.rs`, `apps/or_app/lib/screens/clip_animation_panel.dart`

## What was missing

`docs/reference/capability-matrix.md` carried
`| Motion tracking / stabilization | **MISSING** | — | |`, and the row above it
explained why the corner pin was a different row: "snapping a corner to a feature
in the picture — tracking is its own row". The gap was real. Every transform row on
that page describes a value a person types; nothing measured the picture and wrote
what it found.

The interesting decision was not the algorithm. It was **what a tracked clip is**.
The obvious shape is a tracking document — a solve, four points, a per-frame
correction table, a new node in the project file. That shape buys nothing here and
costs a great deal: it is a second animation domain beside the keyframe one, it
needs its own serialisation, its own undo story, its own preview path, and its own
answer to "what does splitting a tracked clip do". So the answer is the boring one:
**a tracked clip is an animated clip**. The walk measures translation and writes
`x_milli_canvas` and `y_milli_canvas` through the same `timeline.clip.update`
command an inspector keyframe uses. It dirties the project, it bumps the revision,
one undo reverses it, and every rule the recut machinery already has (R6a) applies
without a line of new code.

## The arithmetic that was wrong the obvious way

The first conversion divided the measured pixel shift by the canvas size. That is
correct for exactly one clip: one whose picture happens to fill the canvas, is
uncropped, and is drawn at scale 1. The renderer is why.

`crates/or_render/src/lib.rs`'s fragment stage is
`let crop_size = vec2<f32>(1.0) - settings.crop.xy - settings.crop.zw;` then
`let source_uv = settings.crop.xy + input.uv * crop_size;` and there is no
letterbox or fit step anywhere in that file. A layer's picture is **stretched**
across the canvas, so cropping to half the width doubles the on-screen size of
every remaining source pixel. The canvas therefore cancels out of the conversion:

```
milli-units per source pixel = 1000 * (scale_milli / 1000) / visible_source_pixels
```

and the divisor is the picture's own visible extent, in its own axis. The two axes
do not share a divisor: a milli-unit is a thousandth of the canvas in **that** axis,
so on a 1920 × 1080 canvas one horizontal milli-unit is 1.92 px and one vertical
one is 1.08 px. Ten pixels down a 540-tall picture is 10/540 of the height — 18.5
milli-units, not 10. The lane that pins this carries that sentence as a comment,
because "fixing" the −19 to −10 is the natural mistake.

This was proven red rather than argued: hard-coding the old canvas divisor made
three lanes fail at once (`left: 3 right: 5`, `left: 5 right: 10`, and the identity
lane), and restoring `Picture` made them pass again.

## The walk measures against the PREVIOUS frame

Measuring every frame against the first frame is the obvious reading of "where did
it go", and it fails twice. The shift grows without bound, so a clip that pans past
the search radius stops tracking halfway through the shot; and the cost of the
search would grow with the length of the clip rather than with how far one frame
can move. So each frame is measured against the frame before it and the shifts are
accumulated. `a_pan_longer_than_the_search_radius_is_still_followed_all_the_way`
pans 72 pixels at a 24-pixel radius and asserts the walk still arrives.

A frame that cannot be read sets the previous frame to `None`, so the frame after a
gap becomes a **fresh reference** rather than being measured across the hole, and
the gap is counted and reported. Bridging a hole would invent continuity that was
never measured.

## Three defects the first real run found

The crate was green at 49 lanes before it ever saw a real file. Running
`or timeline follow-motion` against `long720_h264_aac.mp4` found three things no
unit lane had.

1. **The frame was downscaled twice.** The walk pre-computed the working factor and
   the decode adapter downscaled by it, then `analyse_translation` chose its own
   factor from the already-shrunk plane and reported *that* as the source size.
   Measured: `source_width: 640, source_height: 360, working_factor: 1` for a
   1280 × 720 fixture. Fixed by removing the factor from the adapter entirely: it
   returns the decoder's own resolution and the walk alone picks one factor. After:
   `source_width: 1280, source_height: 720, working_factor: 2`.

2. **The walk asked for RGBA it never used.** Every run printed
   `[swscaler @ 0x…] No accelerated colorspace conversion found from yuv420p to rgba.`
   to stderr — a swscale conversion per frame to fill in bytes nobody reads, and
   enough to fail a lane that asserts stderr is empty. The session now asks for
   `DecodeOutput::Nv12` at the picture's own size, so the luma plane arrives first
   and contiguous. **Measured: 11.17 s → 4.53 s** for the same six-second 720p clip.

3. **A user-invisible claim was rewritten.** `crates/or_cli/src/commands.rs` and
   `docs/adr/0007-declarative-motion-scenes-and-procedural-isolation.md` both said
   the CLI links no FFmpeg. That stopped being true when `or session serve` began
   attaching the real export and motion handlers — `or_cli` depends on
   `or_app_bridge`, which links the media stack. Measured: `ldd target/debug/or`
   reports five missing `libav*.so` and `./target/debug/or --help` exits 127 without
   `LD_LIBRARY_PATH`. The boundary is right for the reason that survives (one export
   pipeline, in the layer that owns it), and both places now say that instead.

## The cost, and what moved it

The first honest timing was **1.252 s per frame** on a real 1080p plane. A ten-second
clip would have taken six minutes. Three measured steps fixed it, and each was
chosen by a sweep rather than by taste:

| Change | Effect |
|---|---|
| Skip a candidate once it cannot beat the runner-up (exact bound, checked per row) | 15 270 360 → 76 320 pixel comparisons on an exact match; wall clock unchanged on noise, which is why it was not the answer |
| Cap the patch side at 48 px (`MAX_PATCH_SIDE`) | 1080p frame 658–706 ms → 118–133 ms, **the same estimate to the pixel** for shifts of 4, 12 and 24 |
| Ask the decoder for NV12 luma at source size | 11.17 s → 4.53 s for a 6 s 1280 × 720 clip |

Final: **4.53 s for a 6 s 1280 × 720 clip at working factor 2, about 31 ms per
frame.** The search radius stayed at 24 source pixels: a radius sweep showed radius
8 at ~20 ms, 12 at ~38 ms and 24 at ~130 ms with identical answers, and a 32-pixel
step is only followed at radius ≥ 12.

A measurement lesson worth keeping: **white noise is the one picture a box average
destroys.** Averaging independent samples converges on the mean, so a downscaled
noise field is flat and the estimator answers "no movement" with high confidence
(`dx 0.0 (want 4)` at factor 8). Every tuning sweep therefore used a structured
field — `110 + 50·sin(x/37) + 40·cos(y/53) + 30·sin((x+y)/19)` plus grain — because
tuning against noise picks the defaults for the one input this crate cannot work on.

## The lane that had to be re-aimed twice

The stabiliser's own lane was red for a reason worth recording. Two attempts
asserted the wrong thing:

- `fought < drift` — corrections are by construction the negative of the shake, so
  a stabiliser that does nothing already wins this framing. Measured
  `12 tracked, 19.38 corrected`.
- less jitter *among the corrections* — measured `3 raw, 3.19 corrected`, again a
  tautology in disguise.

The passing form asserts the **path**: `walked` is the tracked measurements,
`corrected` is `walked + correction` per frame, and the lane requires
`jitter(&corrected) < jitter(&walked) / 2.0` where `jitter` is the RMS of
frame-to-frame deltas. AC34 in the spec now forbids the tautological forms by name.

## A real file, not a hardcoded array

The only reachable fixture, `crates/or_media/tests/fixtures/long720_h264_aac.mp4`,
turned out to be a **still** abstract graphic — ASCII dumps of frame 0 and frame 143
show the same block layout. So the bridge lane generates its own footage: a
320 × 240 blurred noise field, cropped with a 6 px/frame pan, written through
`FfmpegExportWriter` as `MatroskaFfv1PcmS16le` (lossless, so the pan survives the
codec) and decoded back. That lane measures the pipeline — encode, decode, luma,
search, channel, file — rather than a pixel array someone typed.

Its sign convention is documented in the lane because it cost one red run: the
window walks RIGHT through the field, so the picture slides LEFT and the measured
`moved_pixels_x` is **−108** for a 114-pixel travel.

## Verification

- `crates/or_track`: **49 lanes**, `cargo clippy -p or_track --all-targets` clean.
- `crates/or_app_bridge`: `tracking_tests` **3 lanes** on real encoded video.
  **Proven red** by deleting `visual.animation = animation;` from the dispatch:
  `left: 0 right: 20`.
- `crates/or_cli`: 4 new lanes — the round trip read from the **saved file**, the
  stabilisation stride, the `--attach` refusal, and a text clip refused before any
  decoder is opened. Whole CLI suite: **68 passed**.
- `apps/or_app`: `test/clip_tracking_panel_test.dart` **4 lanes**, and
  `flutter analyze --no-pub` clean. **Proven red** by pointing Follow motion at the
  stabilising walk: `Expected: [false] / Actual: [true]`.
- Real runs: `long720_h264_aac.mp4` → 145 measurements, 64 keyframes, `0 gaps`,
  factor 2; `phone_portrait_90_h264_aac.mp4` → 25 measurements, display size
  1080 × 1920, factor 3 (rotated media still decodes); `tiny.mkv` → refused with
  `TRACKING_FAILED` / "the tracked patch is too small to measure", which is the
  honest error for a 16-pixel-class fixture.

Every Rust lane that runs the CLI or the bridge needs a loader path —
pre-existing, since an untouched lane fails the same way. On this host that is
`LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"`, the prefix
`~/.cargo/config.toml` pins, and **not** the smaller
`apps/or_app/build/local-deb/ffmpeg-install` that a packaging run leaves behind:
both export `libavutil.so.60`, so the small one loads and then fails six
codec-dependent lanes with sentences naming components it never built
(`no usable H.264 encoder for this export`, `ExportEncodeError("Invalid
argument")` from `wav_stem_export`). With the pinned prefix the whole workspace
is **1771 passed, 0 failed, 40 ignored**, which is the reading this page was
meant to record (`docs/reference/testing.md` carries the correction).

## What is not claimed

Translation only. No rotation, scale or perspective solve, no planar or corner
tracking, no matte. A camera that turns or zooms is not compensated, and a clip
whose picture changes scale keeps its scale. The window is a fixed-size patch grid,
so a subject that leaves the frame or a shot that cuts mid-clip is reported as a
low-confidence measurement rather than followed.

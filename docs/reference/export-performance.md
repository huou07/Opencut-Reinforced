# Export and render performance

Last reviewed: 2026-11-11

Scope: how export and render throughput is measured on a real host, the rows
each machine has recorded, and what those rows already prove about the
pipeline. Workload definitions and the profile contract live in
[export](../features/export.md); this document only carries measurements and the
commands that produce them.

## Measuring

The harnesses are ignored Rust tests in `crates/or_app_bridge/src/preview.rs`
(`mod export_pipeline_tests`). Build them once, then run the binary directly so
every row is taken without cargo in the loop:

```bash
cargo test -p or_app_bridge --release --lib export_media_benchmark --no-run
BIN=$(ls -t target/release/deps/or_app_bridge-* | grep -v '\.d$' | head -1)

# Direct path: one clip covering the canvas, no effects, no text.
OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4 OR_BENCH_FRAMES=300 "$BIN" export_media_benchmark --ignored --nocapture

# One text layer over the same clip.
OR_BENCH_TEXT=1 OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4 OR_BENCH_FRAMES=300 "$BIN" export_media_benchmark --ignored --nocapture

# 4K source scaled down to 1080p.
OR_BENCH_SOURCE=/tmp/or-bench/bench4k.mp4 OR_BENCH_SRC_W=3840 OR_BENCH_SRC_H=2160 \
  OR_BENCH_OUT_W=1920 OR_BENCH_OUT_H=1080 OR_BENCH_FRAMES=150 \
  "$BIN" export_media_benchmark --ignored --nocapture

# One stage at a time: decode, render, encode. A no-text render without
# OR_BENCH_SCALED=1 is a decode passthrough: one covering clip with no effects
# and no text returns the decoded frame before the compositor runs. Add the
# knob to measure the composited stage (and a text row) fairly.
OR_BENCH_MODE=render OR_BENCH_SCALED=1 OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4 OR_BENCH_FRAMES=300 "$BIN" export_media_benchmark --ignored --nocapture
OR_BENCH_MODE=render OR_BENCH_SCALED=1 OR_BENCH_TEXT=1 OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4 OR_BENCH_FRAMES=300 "$BIN" export_media_benchmark --ignored --nocapture
OR_BENCH_MODE=decode OR_BENCH_NV12=1 OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4 OR_BENCH_FRAMES=300 "$BIN" export_media_benchmark --ignored --nocapture

# A real project through the path the Export dialog starts.
OR_PROJECT_BENCH=/tmp/or-bench/opaque.orproj OR_PROJECT_BENCH_PROFILE=mp4 \
  "$BIN" export_project_benchmark --ignored --nocapture

# Only the audio pre-decode stage of that project.
OR_PROJECT_BENCH=/tmp/or-bench/multiaudio.orproj OR_PROJECT_BENCH_MODE=audio \
  "$BIN" export_project_benchmark --ignored --nocapture
```

Two rules decide whether a row means anything:

- Measure on an idle machine. A concurrent `cargo` build halved the same row
  (225 fps against 243 fps), which is larger than most optimisations.
- Repeat every row. Run-to-run spread on this hardware reaches ±8 %.

The product ships its own FFmpeg, so a row must run against that build, not a
system one: macOS needs
`DYLD_FALLBACK_LIBRARY_PATH=<prefix>/lib`, Linux needs
`LD_LIBRARY_PATH=<prefix>/lib` when the prefix is not on the default search
path. Linux and Windows hosts build that prefix from the repository scripts
(`scripts/build_linux_ffmpeg.sh`, `scripts/build_windows_ffmpeg.sh`) so the
encoders the row claims are the encoders the build contains; a prefix built by
hand is where both hosts lost H.264 once already.

`OR_BENCH_MODE=encode` is an encoder ceiling taken with blank NV12 frames, not an
export row. Leave `OR_BENCH_MODE` unset for a full-pipeline number.

## Machines

| Host | CPU | GPU path | OS | Packaged FFmpeg |
|---|---|---|---|---|
| MacBook Air | Apple M5, 10 cores, 16 GB | Metal / VideoToolbox | macOS 27.2 | 8.1.3, `h264_videotoolbox` |
| Debian | Intel Core i5-13500T, 20 threads, 15 GB | Intel UHD 770 / VAAPI | Debian 13, kernel 7.2.6 | 8.1.3 with `h264_vaapi`, `h264_nvenc`, `libx264` |
| Windows 11 | Intel Core 5 120U, 15.7 GB | Intel Graphics / Vulkan / Media Foundation | Windows 11 26200 | 8.1.3, `h264_mf`, `h264_nvenc`, `aac` |

## 2026-11-06 rows — GPU text compositing

Measured at `8dc2e3ff` (branch `perf/gpu-text-composite`, parent `7bb42803`),
`--release`, 300 frames, `/tmp/or-bench/bench1080.mp4` on all three hosts, on an
idle machine. "Before" is the parent commit measured in the same session by
interleaving the two binaries, not a number taken from an older document: the
host load moved absolute fps by a factor of two between runs, so only an
interleaved A/B is comparable.

macOS M5 (VideoToolbox H.264, 300 frames):

| Workload | Before | Now |
|---|---|---|
| MP4 quality, one clip | 241.8 / 242.3 / 244.4 | 241.8 / 242.3 / 244.4 |
| MP4 quality, one text layer | 112.5 | 208.5 / 224.5 / 233.2 |
| Render only, no text | 1288 | 1278 / 1342 / 1354 |
| Render only, one text layer | 126.6 | 283 / 285 / 313 |

macOS stage ceilings after the change: render 1342 fps without text and 313 fps
with one text layer (was 1279 / 130). VideoToolbox H.264 blank frames 280.9 fps,
so the text path is now encoder-bound rather than compositor-bound. The two
render rows in that table were not the same stage: the no-text row took the
direct decode path while the text row composited and waited for its readback.
The 2026-11-07 section below repeats them like for like.

Debian 13 (VAAPI H.264, 150 frames for the export rows):

| Workload | Before | Now |
|---|---|---|
| MP4 quality, one clip | 225.0 / 232.8 | 225.0 / 232.8 |
| MP4 quality, one text layer | 34.4 | 62.3 / 65.3 |
| Render only, no text | 700.2 | 698.9 / 707.8 / 719.4 |
| Render only, one text layer | 34.4 | 49.5 / 49.9 / 50.4 |
| Encoder only (blank NV12, 150 frames) | — | 442.7 / 445.2 / 446.1 / 447.6 |

The Debian host composites on its integrated Intel UHD 770 through Vulkan
(`OR_EXPORT_BENCH_ADAPTER Intel(R) UHD Graphics 770 (ADL-S GT1) (Intel
open-source Mesa driver, Vulkan)`), not on a software rasteriser. The text rows
in this table composite and wait for the NV12 readback on every frame, while the
no-text rows took the direct path; the like-for-like rows in the 2026-11-07
section show what the text layer itself costs (within noise). The gap between
this host's integrated device and the Windows one is measured but not explained —
see "Known limits". Output bytes are unchanged by the compositor: 6 237 429
without text and 6 222 521 with text, LSB-identical at the same settings.

Windows 11 (Media Foundation H.264, 300 frames):

| Workload | Before | Now |
|---|---|---|
| MP4 quality, one clip | refused | 121.5 / 121.6 / 121.7 |
| MP4 quality, one text layer | refused | 74.7 / 78.2 / 79.4 |
| Render only, no text | 189.7 | 188.2 / 188.2 / 188.5 |
| Render only, one text layer | 32.9 | 91.3 / 99.4 / 101.8 |

Windows MP4 rows exist for the first time: the rebuilt prefix carries
`h264_mf` (Media Foundation), `h264_nvenc` and `aac`, and the encoder probe
reports a Constrained Baseline H.264 stream with an AAC LC track.

Encoder actually used, per host — read from stderr and confirmed with `ffprobe`
on the produced file, never from the profile name:

| Host | Encoder evidence | Stream |
|---|---|---|
| macOS | `h264_videotoolbox` selected by `FfmpegExportWriter` | h264 High 1920×1080 + aac LC |
| Debian | `[CUDA @ …] Could not dynamically load CUDA` then `[h264_vaapi @ …] No quality level set; using default (20).` | h264 High 1920×1080 yuv420p + aac LC |
| Windows | Media Foundation path (no CUDA, no QSV driver); `ffprobe` shows Constrained Baseline | h264 Constrained Baseline 1920×1080 + aac LC |

## 2026-11-07 rows — the text row measured a different stage

At `b1347dfa` (branch `mission/hardware-profiles-and-polish`), 300 frames of the
same `/tmp/or-bench/bench1080.mp4` fixture, 1920×1080, one idle machine per host.
The commit adds `OR_BENCH_SCALED=1`, which shrinks the clip by one thousandth so
`clip_covers_output` declines; both the no-text and text rows then run the same
compositor and the same synchronous readback. Without the knob, a no-text render
is a decode passthrough and the comparison is meaningless.

| Workload | macOS M5 | Debian (UHD 770) | Windows (Intel Graphics) |
| --- | --- | --- | --- |
| Full MP4, one clip | 221.8 | 260.7 | 128.2 |
| Full MP4, one text layer | 219.5 | 196.1 | 95.6 |
| Compositor + sync readback, no text | 116.2 | 88.2 | 41.0 |
| Compositor + sync readback, one text layer | 115.4 | 87.1 | 40.9 |
| Decode only, NV12 | 587.4 | 768.6 | 208.6 |
| Decode only, RGBA | 191.7 | 279.5 | 57.8 |
| Encoder ceiling, blank NV12, 150 frames | 275.7 | 444.3 | 257.1 |

The text layer itself costs 0.7 % on macOS, 1.3 % on Debian and 0.2 % on Windows
once both rows take the same path, so there is no text-compositing problem to
fix: the earlier "6–8× text" reading compared a passthrough with a composited
frame. What the full-pipeline rows still show is the compositor pass plus the
GPU YUV conversion replacing the copy-free passthrough: about 1 % on macOS (the
VideoToolbox encoder is the ceiling), 25 % on Debian and 25 % on Windows. The
fully synchronous pipeline (compositor plus an immediate readback) runs at
8.6 ms/frame on the Apple GPU, 11.3 ms on the UHD 770 and 24.4 ms on the Windows
machine; the export writer queues that readback, which is why the full-pipeline
text row reaches 196 fps on Debian even though the same stage path measures
87 fps.

The Windows render rows are also the slowest of the three on identical work, and
its decode-only NV12 row (208.6 fps) is well below Debian's (768.6 fps), so the
Windows gap is decode throughput and CPU, not the compositor. A hardware Media
Foundation MFT exists (`h264_mf -hw_encoding 1 -pix_fmt nv12` selects "Intel(R)
Quick Sync Video H.264 Encoder MFT") but measured slower than the software MFT in
the command-line test, and the encoder is not the Windows bottleneck (257 fps
ceiling against a 128 fps pipeline), so it is not integrated.

### Container and codec rows at the final revision

Same fixture, same 150-frame window, no text, measured on each host at the
final revision of the branch. Byte counts are identical across hosts because
VP9 CRF and FFV1 are rate-independent: the three encodes are the same file.

| Host | WebM VP9/Opus | WebM bytes | Matroska FFV1/PCM | Lossless bytes |
|---|---|---|---|---|
| macOS M5 | 37.1 fps | 4,109,503 | 42.3 fps | 39,278,557 |
| Debian (no GPU) | 25.1 fps | 4,109,503 | 33.4 fps | 39,278,557 |
| Windows (Core 5 120U) | 9.4 fps | 4,109,503 | 6.6 fps | 39,278,557 |

Re-checked at the scissor revision (`f0b44a24`) with one text layer, 150 frames.
macOS: MP4 213.7 fps (5,904,842 B, `h264` High `yuv420p` + `aac` LC 48 kHz
stereo), WebM 54.5 fps (3,600,271 B, `vp9` Profile 0 + `opus`), Matroska 54.6 fps
(47,874,201 B, `ffv1` `bgra` + `pcm_s16le`). Debian: MP4 114.3 fps (6,222,521 B,
`h264` High + `aac` LC), WebM 24.3 fps (3,606,822 B, `vp9` + `opus`), Matroska
32.2 fps (47,874,935 B, `ffv1` + `pcm_s16le`). The Debian MP4 row with text has
climbed from 62.5 fps at `b3650587` to 114.3 fps. Windows at the same revision:
MP4 81.7 fps (5,895,002 B, `h264` Constrained Baseline + `aac` LC), WebM 9.0 fps
(3,615,894 B), Matroska 6.4 fps (47,874,924 B).

A 4K source is now measured on the two hosts that encode H.264 through the
pinned runtime, 100 frames of the same 3840×2160 fixture, scaled to a 1080p
canvas and then kept at 4K:

| Host | 4K → 1080p | 4K → 4K (direct path) | Encoder evidence |
| --- | --- | --- | --- |
| Debian | 45.8 fps (3,353,843 B) | not measured | `h264_vaapi` |
| Windows | 14.6 fps (3,478,383 B) | 35.2 fps (6,119,753 B) | `[h264_mf @ …] MFT name: 'H264 Encoder MFT'` |

The Windows downscale row was 6.8 fps before this session; the 4K→4K row is
faster than the downscale because it matches the source size exactly and takes
the direct NV12 path with no scaler and no compositor pass, so it measures the
encoder rather than the pipeline.

One caveat the text rows made visible: with a text layer the byte counts are no
longer identical across hosts (47 874 201 / 47 874 935 / 47 874 924 for lossless),
because the composited frame reaches the encoder through the GPU YUV conversion
and drivers round it differently. The no-text rows above stay byte-identical
because that path copies the decoder's planes untouched. Nothing on the codec path changed
after the rows above, so those host rows still describe these containers, and the
text column now shows the scissor helping the VP9 path as well (32.7 → 54.5 fps).

`ffprobe` on all three outputs: `vp9` Profile 0 + `opus` in `matroska,webm`, and
`ffv1` + `pcm_s16le` in `matroska,webm` — the encoders the profile names, not
the profile label. WebM and lossless are software-only paths on every host, so
their rows track CPU throughput rather than the GPU compositor; Windows WebM is
the slowest row in the whole table and remains a known limit, not a regression
(the parent build measured 8.4 fps there).

Re-measured at the final revision of the branch (`ba0034ff`) as a smoke check:
macOS render 1311 fps / 226 fps (text) and MP4 216.8–234.1 fps / 167.0–181.9 fps
(text); Debian render 698.9 / 49.2 fps and MP4 150 frames 239.6 / 62.5 fps;
Windows render 142.0 / 89.7 fps and MP4 114.0 / 76.0 fps. The spread between
batches is host load, not a code change: the three-host tables above were taken
in one quiet window.

Re-measured once more after the video-clip-audio work (`0eb453c8`), same
fixture and profile, MP4 quality: macOS 234.1 fps (300 frames, 11,267,668
bytes) and 223.6 fps with text (11,732,698 bytes); Debian 232.0 fps over 150
frames (6,237,429 bytes, `ffprobe` h264 High + aac LC); Windows 111.5 fps over
150 frames (6,055,754 bytes, `ffprobe` h264 Constrained Baseline + aac LC, and
the writer now logs `[h264_mf @ …] MFT name: 'H264 Encoder MFT'`, which is the
encoder itself rather than an inference from the profile). The audio work adds
nothing to these rows because the fixture has no audio stream.

## Copy-free plane handoff (2026-11-06)

The direct export path (one covering clip, no effects, no text) used to copy the
decoder's 3.1 MiB NV12 frame into `Nv12Planes` on every frame even though the
frame lease already owns the bytes behind an `Arc`. `Nv12Planes` now holds either
owned planes or a window into that shared buffer, and `VideoFrame::shared_bytes`
offers it directly.

| Host | Frames | Before | After | Delta |
| --- | --- | --- | --- | --- |
| macOS M5 | 300 | 241.9 / 242.9 / 246.6 / 248.0 | 243.0 / 247.7 / 247.8 / 248.5 | ≈ +1.2 % (median 244.8 → 247.8) |
| Debian (UHD 770) | 300 | 247.7 / 256.1 / 256.5 | 260.5 / 260.5 / 262.2 | ≈ +1.7 % (median 256.1 → 260.5) |

Output bytes are identical before and after on both hosts (11 267 668 on macOS,
12 122 320 on Debian at 300 frames), so the copy was pure overhead. It is a
small win: the removed copy is cheaper than a pixel-format conversion, and the
gain shows up mainly because one allocation per frame disappears.

## Ink-rectangle scissor (2026-11-06)

A text rasterisation is a full-canvas RGBA buffer that is transparent almost
everywhere, so the compositor used to shade every canvas pixel for it on every
frame. `TextRasterizer` now reports the bounding box of pixels with alpha, the
layer carries it as an optional scissor and the compositor clips the draw to that
rectangle; a rasterisation with no ink is skipped entirely. The scissor is only
used for an untransformed, uncropped text layer with no effects, because a moved
or scaled layer paints outside its canvas rectangle and an effect can spread
pixels past the glyphs; both fall back to blending the whole layer.

| Host | Workload | Frames | Before | After | Delta |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | render-only, one text layer | 300 | 219.5 / 246.2 / 247.9 | 385.2 / 388.8 / 374.9 | ≈ +56 % |
| macOS M5 | MP4 quality export, one text layer | 150 | 188.4 / 204.7 | 215.5 / 221.2 | ≈ +9 % |
| Debian (UHD 770) | render-only, one text layer | 300 | 50.4 / 49.7 / 50.0 | 52.8 / 52.3 / 52.2 | ≈ +4.6 % |
| Debian (UHD 770) | MP4 quality export, one text layer | 150 | 60.6 / 75.9 | 89.6 / 76.7 | inconclusive (VM variance) |

The scissor only skips fragments the layer never wrote, so it must not change the
picture: a 30-frame text export at 1080p compares at `PSNR y:inf` (bit-identical
pixels, 1 209 179 bytes on both sides).

The Debian row is the honest limit of this change: on macOS the blend was fill
bound, so clipping it to the ink was worth half the frame time again, while on
Debian only a few percent moved. That means the Debian compositor spends most of
its frame somewhere other than text fragments — the same host runs the no-text
direct path at ~700 fps and any composited frame at ~50 fps, so the cost is in
the composited path itself (plane upload, pass, readback), not in the text layer.
The cause is recorded as unresolved rather than guessed at, but two probes
narrow it. Render-only with one text layer at a series of canvas sizes on Debian
runs 355 fps at 160x90, 206 at 320x180, 158 at 640x360, 68.8 at 1280x720 and 53.6
at 1920x1080, while `OR_BENCH_MODE=decode` stays flat at ~270 fps — so the cost
tracks canvas memory traffic, not frame count. And lossless `MKV`, which reads
back 8.3 MiB of RGBA instead of 3.1 MiB of NV12, measures 55.5 fps against MP4's
53.4 fps at 1080p, so the readback is not the constraint. That leaves the plane
upload into the compositor (about 225 MB/s effective on this host) as the likely
term, which is exactly what importing hardware decoder frames instead of
software planes would remove.

## Hardware decode, measured and not adopted (2026-11-06)

The macOS runtime is built with `--enable-videotoolbox` but only for the H.264
*encoder*; decode runs through libavcodec on the CPU. That looked like a gap
worth closing, so it was measured before anything was built into the app.

A build with the VideoToolbox hwaccel enabled (`--enable-hwaccel=h264_videotoolbox,hevc_videotoolbox`,
verified as `CONFIG_H264_VIDEOTOOLBOX_HWACCEL 1` in `config_components.h`) was
produced and compared on a 4K H.264 fixture (3840×2160, 200 frames,
`/tmp/or-bench/bench4k.mp4`, `libx264 -preset ultrafast -crf 26`):

| Path | Wall time, three runs | Rate |
| --- | --- | --- |
| software libavcodec (`ffmpeg -i … -f null -`) | 0.16 / 0.19 / 0.17 s | ≈1176 fps |
| VideoToolbox (`ffmpeg -hwaccel videotoolbox … -f null -`) | 1.32 / 1.34 / 1.33 s | ≈150 fps |

Software decode of 4K H.264 on this host is already far faster than the
hardware path, whose frame transfer to system memory dominates. Since OR's
pipeline consumes system-memory frames (the compositor uploads them itself),
hardware decode would be a regression here, not a win: nothing was integrated,
and the recipe keeps the minimal `--disable-everything` posture rather than
carrying a hwaccel it does not use.

The same reasoning applies to the Windows and Linux rows: their decode is
CPU-side, and the measured encode ceilings above (Media Foundation on Windows,
`h264_vaapi` on Debian) show the pipeline is not decode-starved at 1080p.

The two Intel hosts were then measured on 2026-11-07 rather than argued from
the macOS result. Both probes intentionally include the frame transfer, because
OR's compositor consumes system-memory NV12 and would pay it too.

Debian, 300 frames of the 1080p fixture, decode to raw NV12 on `/dev/null`
(static probe build in `~/or-build/ffmpeg-decode-probe`, three runs each):

| Decode path | Wall time | Rate |
| --- | --- | --- |
| software libavcodec | 0.388 / 0.404 / 0.481 s | ≈743 fps |
| VA-API + `hwdownload,format=nv12` | 0.364 / 0.492 / 0.511 s | ≈610 fps |

Windows 11, same 12-second fixture decoded and re-encoded through `h264_mf`
(the encoder is identical in both arms, so the difference is the decoder):

| Decode path | Wall time | Rate |
| --- | --- | --- |
| software libavcodec | 1.437 / 1.454 / 1.491 s | 264 fps |
| D3D11VA + download | 1.515 / 1.524 / 1.561 s | 253 fps |

Hardware decode is 5–18 % slower than software decode on both hosts, and the
export's own decode row (772.6 fps on Debian, 214.7 fps on Windows) is already
far above the composited export rate. Integrating a hwaccel would need a
GPU-resident compositor input to pay off; wgpu has no VAAPI or D3D11VA surface
import, so the frames would be copied back anyway. Not integrated, with the
numbers above as the reason.

## Stage concurrency (2026-11-06)

Per-core and per-GPU-engine counters, taken while the harness ran the same
1080p fixture. They answer "which stage owns the machine", not "how many
workers could exist".

- Debian (20 threads, no display GPU; 600 frames, text layer): the render stage
  ran at 49.8 fps while the busiest core sat at 15.4 % and the mean over all 20
  cores was 3.0 % — about 0.6 cores in total. The full export (84.6 fps,
  VAAPI `h264_vaapi`) used about 1.2 cores with a 20 % peak. Nothing there is
  waiting on a thread pool: the stage is one serial chain of decode, upload,
  composite and submit, and hardware encode is off the CPU.
- Windows (12 logical, Media Foundation): a 1080p export at 111 fps moved the
  GPU engine counters by at most 0.2 % on the 3D engine and produced no
  `engtype_VideoEncode` samples at all, so the MFT in use on this host is the
  software H.264 encoder, not the hardware one. The row is CPU-bound.
- macOS: per-core and per-GPU counters were **not measured**. `powermetrics`
  is the only source for per-core residency and GPU busy on this OS and it
  requires root, which this session does not take. The VideoToolbox rows are
  therefore evidence about wall-clock throughput only.

## What the rows prove

- Compositing text over an NV12 frame on the GPU removes the text penalty. The
  old path refused the NV12 layer as soon as any text clip was active, decoded
  every frame to RGBA on the CPU (5.7 ms against 0.7–2 ms) and uploaded a
  full-canvas RGBA layer per frame. The new path keeps the video in NV12
  planes, converts BT.601 limited range to RGB in the layer shader, and
  composites into a pooled target; the text layer uploads once per cache id.
  Text rows improved 2.3–2.5× on macOS, 2.8–3.1× on Windows and 1.45× on
  Debian, while the no-text rows stayed at parity on all three hosts.
- Export is encode-bound on macOS now, with the text row at 208–233 fps against
  a 280.9 fps VideoToolbox ceiling and a 1278–1354 fps render stage.
- The picture is preserved: PSNR against the parent build is 42.9 dB luma /
  40.6 dB average on the MP4 quality profile and 41.3 dB on WebM. The shader
  deliberately inverts BT.601 because libswscale decodes NV12 with its default
  matrix and frames carry no colour metadata; an earlier BT.709 inverse
  measured 24.9 dB, a visible colour shift.
- Windows was never limited by the operating system. The installed prefix had
  been built before the recipe gained Media Foundation support and without
  ffnvcodec headers; rebuilding it produced `h264_mf`, `h264_nvenc` and `aac`,
  and MP4 exports at 121 fps. The same was true on Debian, whose prefix had
  been configured with the minimal macOS-style arguments instead of the Linux
  build: `scripts/build_linux_ffmpeg.sh` now builds that recipe on any Debian
  host and asserts the encoders in `config_components.h` before `make`.
- VAAPI carries a quality ladder (`[h264_vaapi] No quality level set; using
  default (20)` is gone) and the audio pre-decode scales with the machine.

## 2026-11-07 rows — keyframe baseline

Measured at `4cf49782` with the harness fix `13dca62d` on the MacBook Air M5,
300 frames, `/tmp/or-bench/bench1080.mp4`, `--release`, idle machine, two runs
per row (full pipeline, `OR_BENCH_MODE` unset):

| Row | fps |
|---|---|
| MP4 H.264 + AAC | 239.6, 245.6 |
| MP4 H.264 + AAC + one text layer | 240.4, 234.7 |
| MP4 H.264 + AAC, animated scale keyframes (`OR_BENCH_ANIM=1`) | 238.9, 243.8 |

Animated rows are measured at `37f39a67`; the keyframes sample once per frame
and the row stays inside the static spread, so animation does not add a
measurable export cost on this host. Debian animated rows were re-taken at
`ab5d4620` (below); Windows animated rows are not taken.

These match the 2026-11-06 rows within run-to-run spread (242 and 208–233), so
the keyframe plumbing did not move the static path: a clip with no keyframes
skips the per-frame sampling (`ClipAnimation::is_empty`) and reads its static
transform exactly as before.

### Debian rows at `37f39a67`

Measured on the Debian host (Intel UHD 770 through Vulkan, `h264_vaapi`
encoder, GPL FFmpeg prefix `~/or-build/ffmpeg-8.1.3-install`), 300 frames,
1920x1080, one run per stage unless noted:

| Stage | fps |
|---|---|
| Decode only (`OR_BENCH_MODE=decode`) | 273.8, 276.8 |
| Encode only (`OR_BENCH_MODE=encode`) | 454.3, 447.8 |
| Render only, video (`OR_BENCH_MODE=render`) | 745.9, 779.2 |
| Render only, one text layer | 52.6, 53.2 |
| Full MP4, video only | 256.0, 260.6 |
| Full MP4, one text layer | 65.6, 83.2, 68.1, 59.8 |

The video-only full pipeline improved from 225 fps (2026-11-06) to 256–261; that
path decodes NV12 and hands the planes to the encoder without compositing. Any
text or effect layer forces the composited path: an RGBA target, two full-screen
NV12 conversion passes and two texture-to-buffer copies, then a blocking
`device.poll(PollType::Wait)`. Temporary `OR_TRACE_COMPOSE` instrumentation
(not committed) put the CPU submit at 25–74 µs and the poll at 13.0–14.2 ms per
1080p frame, while the text raster cache hit in 2–4 µs and layer setup took
0.5–0.8 ms. The text row is therefore readback-bound, not shaping-bound; it is
also why the same workload beats 300 fps on the M5 (≈3 ms for the same path).
The one-pass conversion above removes the two extra passes and the per-row
repack at `1feb6108`; what remains is the 1080p host copy itself (~6 ms measured
by the probe) plus the blocking poll, so asynchronous or GPU-resident readback
is still the next step.

A readback probe (`cargo test -p or_render --release readback_cost_by_size
-- --ignored --nocapture`) separates the fixed part from the size part on the
same host: a plain RGBA texture copy to host memory costs 0.56 ms at 64x64,
1.13 ms at 640x360 and **6.15 ms at 1920x1080** (~1.3 GB/s). The composited
NV12 readback costs about twice that because it adds two full-frame conversion
passes and one copy per plane, which is the 13–14 ms seen above: the ceiling is
the host copy plus conversion, not a fixed driver stall.
### Windows rows at `37f39a67`

Measured on the Windows 11 host (Intel Graphics through Vulkan, Media Foundation
encoder), 300 frames, 1920x1080, `C:/Users/hp/bench1080.mp4`:

| Stage | fps |
|---|---|
| Decode only | 63.8 |
| Encode only (Media Foundation) | 278.1 |
| Render only, video | 214.4, 210.2 |
| Render only, one text layer | 104.4, 104.6 |
| Full MP4, video only | 129.1, 127.2 |
| Full MP4, one text layer | 78.8, 82.6 |

The full MP4 row improved from 121 fps (2026-11-06) and the render row from 188;
the text row is unchanged within spread. Unlike Debian, one text layer costs
Windows about 2x rather than 14x: the composited readback is cheaper on this
driver, which is consistent with the readback explanation above and with the
earlier note that the Windows text row was roughly half the Debian one.

### Animated rows (Debian at `ab5d4620`, Windows at `a0d33bc1`)

The same `OR_BENCH_ANIM=1` knob (three scale keyframes, 1000 → 1120 → 1000),
300 frames, `--release`, one-pass conversion:

| Host | Row | fps |
|---|---|---|
| Debian / UHD 770 | MP4 H.264 + AAC, animated | 260.6, 260.6 |
| Debian / UHD 770 | MP4 H.264 + AAC, animated + one text layer | 119.2, 96.7 |
| Windows / Intel Graphics | MP4 H.264 + AAC, animated | 126.9 |
| Windows / Intel Graphics | MP4 H.264 + AAC, animated + one text layer | 80.0 |

Animation samples one transform per frame and the composited path already runs
every frame, so each animated text row sits inside its host's static text
spread (Debian 101.9–118.3, Windows 78.8–88.0); the sample itself is not
measurable next to the readback cost. Windows video-only animation costs
about 5 % against its static row (126.9 vs 133.9–135.1).

## 2026-11-07 rows — one-pass NV12 conversion

Measured at `1feb6108` (branch `mission/hardware-profiles-and-polish`),
`--release`, 300 frames, `bench1080.mp4`, idle machine. The composited path no
longer converts with two full-screen render passes and two padded copies; one
compute shader writes a tight NV12 buffer and the readback copies it once.
"Two-pass" is the same binary at `07d91f64` measured earlier in the session, not
an interleaved A/B, so treat small deltas as spread.

Debian 13 (Intel UHD 770, Vulkan, VAAPI H.264):

| Workload | Two-pass | One compute pass |
|---|---|---|
| Render only, one text layer | 52.6 / 53.2 | 109.1 / 111.3 / 111.9 |
| Full MP4, one text layer | 59.8 / 65.6 / 68.1 / 83.2 | 106.5 / 109.4 / 111.9 |
| Full MP4, no text | 256.0 / 260.6 | 260.5 |

The composited Debian ceiling roughly doubled. The video-only row is unchanged
because that path still hands decoder NV12 straight to the encoder.

macOS M5 (VideoToolbox):

| Workload | Two-pass | One compute pass |
|---|---|---|
| Full MP4, one text layer | 240.4 / 234.7 | 219.8 / 229.2 / 231.7 / 236.7 / 243.6 |
| Full MP4, no text | 239.6 / 245.6 | 242.7 / 243.9 |

Text stays inside the run-to-run spread (the Apple GPU already paid ~3 ms for
the old conversion), so no change is claimed there.

Windows 11 (Intel Graphics, Vulkan, Media Foundation):

| Workload | Two-pass | One compute pass |
|---|---|---|
| Full MP4, one text layer | 78.8 / 82.6 | 70.3 / 74.2 / 74.9 |
| Render only, one text layer | 104.4 / 104.6 | 96.0 / 96.8 |
| Full MP4, no text | 129.1 / 127.2 | 133.9 / 134.7 / 135.1 |

This driver runs the compute conversion about 8 % slower than the two render
passes on the text workload, while the video-only row moves up slightly. Both
hosts report Vulkan, so the choice cannot be made from the backend name. The
renderer therefore times both conversions once on the first composited frame
and keeps the faster one for the life of the device; the rows above are the
measurement that decision is based on. The first frame pays for the warm-up
(two conversions per path), which is inside the noise of a delivery export.

### After the per-device choice

The renderer times both conversions once on the first composited frame and keeps
the faster one for the life of the device. Rows with that choice in place:

| Host | Full MP4, one text layer | Full MP4, no text |
|---|---|---|
| macOS M5 (Metal, VideoToolbox) | 232.2 / 235.4 | — |
| Debian 13, Intel UHD 770 (Vulkan, VA-API) | 101.9 / 104.9 / 118.3 | 256.5 |
| Windows 11, Intel Graphics (Vulkan, Media Foundation) | 88.0 | 135.1 |

The Windows row is above both previous variants (78.8 / 82.6 with two passes,
70.3–74.9 with the forced compute pass) because the choice now picks the two
render passes there and the run followed a warm build; it is one run, so treat
the size of the gain as indicative rather than settled.

## 2026-11-07 rows — queued NV12 readback

Measured at `02cd025c` against its parent `69aa1b31` on the same three hosts,
`--release`, 300 frames, 1080p `bench1080.mp4`, idle machine, one text layer,
`mp4`/`h264` profile. The renderer no longer blocks on its own readback: it
queues the colour conversion and the map, and the export's writer thread waits
for that submission before it hands the planes to the encoder. The render
thread is therefore free to decode and rasterise the next frame while the GPU
converts this one. Each host was measured by checking out the parent, rebuilding
and running the same row in the same session, so the numbers are an interleaved
A/B and not a comparison with an older document.

Debian 13, Intel UHD 770 (Vulkan, `h264_vaapi`):

| Row | Parent `69aa1b31` (waited readback) | `02cd025c` (queued readback) |
|---|---|---|
| Full MP4, one text layer | 107.9 | 190.6 / 193.6 / 198.0 / 201.2 |
| Full MP4, one text layer, animated clip | — | 195.9 |
| Render stage only, one text layer | 52.6 / 53.2 at `1feb6108` | 115.8 |
| Full MP4, no text | — | 260.7 |
| Decode only, NV12 | — | 772.6 |

Both exports are byte-identical: `md5 540f516aeedc13b29cfbcdd3959eb164` for the
parent's file and for the queued one, 12,099,456 bytes each. The 1.77× on the
composited row therefore costs nothing in picture.

macOS M5 (Metal, VideoToolbox):

| Row | Parent `69aa1b31` | `02cd025c` |
|---|---|---|
| Full MP4, one text layer | 179.9 / 196.4 / 212.9 | 187.3 / 190.6 / 215.8 / 220.6 |
| Full MP4, one text layer, animated clip | — | 222.0 |
| Full MP4, no text | — | 228.1 |
| Render stage only, one text layer | — | 256.3 |
| Decode only, NV12 | — | 547.6 |

The two distributions overlap, so no change is claimed on this host: the Apple
GPU already finishes the conversion inside the frame's other work. The decoded
pictures are identical between the two revisions (`PSNR y:inf u:inf v:inf`);
only the bitstream bytes move run to run, because the VideoToolbox encoder is
not bit-exact.

Windows 11, Intel Graphics (Vulkan, Media Foundation):

| Row | Parent `69aa1b3` | `02cd025` |
|---|---|---|
| Full MP4, one text layer | 81.7 / 82.6 | 105.2 / 105.2 |
| Full MP4, one text layer, animated clip | — | 105.2 / 105.2 |
| Full MP4, no text | — | 136.5 / 138.0 |
| Render stage only, one text layer | — | 104.7 / 109.4 |
| Decode only, NV12 | — | 214.7 / 214.8 |

The queued readback is worth +27 % on the composited row here and keeps the
video-only row where it was. The render-stage-only row no longer has a queue to
hide behind, so it stays latency-bound at about 108 fps: that row measures one
serialised submit-wait round trip per frame and is not the export's ceiling.

### What the queue costs

The queue holds at most `EXPORT_RENDER_AHEAD` frames (2, `OR_EXPORT_RENDER_AHEAD`
overrides it) plus the one the render thread is building, so at most four
1080p NV12 buffers are in flight — about 25 MB with the pooled staging buffers.
A frame that is dropped without resolving waits for its own submission and
unmaps its buffer in `Drop`, so the pool can hand it out again.

## 2026-11-07 matrix — formats, profiles and stages at `480e0a53`

One revision, one fixture, one session per host: `--release`, 300 frames of
1080p `bench1080.mp4`, one text layer, idle machine, the product's own FFmpeg
prefix. Every row was produced by the same ignored Rust benchmark
(`export_media_benchmark`) so a row differs from its neighbour only in the
setting named beside it. `fps` is frames of output per second over the whole
pipeline; `render-only` measures the renderer without an encoder, `decode-only`
the decoder alone with `OR_BENCH_NV12=1`, and `encode-only` a blank NV12 frame
through the encoder.

macOS M5 (Metal, `h264_videotoolbox`):

| Row | fps |
|---|---|
| MP4 H.264/AAC, no text | 243.5 |
| MP4 H.264/AAC, one text layer | 240.6 / 237.3 |
| MP4, text plus animated clip | 239.3 |
| WebM VP9/Opus, one text layer | 53.0 |
| Matroska FFV1/PCM (lossless), one text layer | 52.0 |
| MP4, one text layer, Speed quality | 238.0 |
| MP4, one text layer, Quality quality | 236.6 |
| Render stage only, one text layer | 303.6 |
| Decode only, NV12 | 1390.4 / 1486.6 / 1460.5 |
| Decode only, RGBA | 412.7 |
| Encode only, blank NV12 | 280.8 |
| 4K source into 1080p, one text layer | 106.7 |
| 4K source into 4K, one text layer | 63.1 |

Debian 13, Intel UHD 770 (Vulkan, `h264_vaapi`), adapter
`Intel(R) UHD Graphics 770 (ADL-S GT1)`, Mesa 25.0.7:

| Row | fps |
|---|---|
| MP4 H.264/AAC, no text | 256.7 |
| MP4 H.264/AAC, one text layer | 193.1 / 195.5 |
| MP4, text plus animated clip | 196.0 |
| WebM VP9/Opus, one text layer | 25.4 |
| Matroska FFV1/PCM (lossless), one text layer | 32.6 |
| MP4, one text layer, Speed quality | 203.9 |
| MP4, one text layer, Quality quality | 198.5 |
| Render stage only, one text layer | 119.5 |
| Decode only, NV12 | 766.8 |
| Encode only, blank NV12 | 454.9 |
| 4K source into 1080p, one text layer | 45.1 |
| 4K source into 4K, one text layer | 47.9 |

Windows 11, Intel Graphics (Vulkan, Media Foundation), adapter
`Intel(R) Graphics (Intel Corporation, Vulkan)`:

| Row | fps |
|---|---|
| MP4 H.264/AAC, no text | 134.7 |
| MP4 H.264/AAC, one text layer | 103.8 / 105.7 |
| MP4, text plus animated clip | 104.2 |
| WebM VP9/Opus, one text layer | 10.8 |
| Matroska FFV1/PCM (lossless), one text layer | 14.3 |
| MP4, one text layer, Speed quality | 104.8 |
| MP4, one text layer, Quality quality | 103.4 |
| Render stage only, one text layer | 124.5 |
| Decode only, NV12 | 215.2 |
| Encode only, blank NV12 | 274.2 |

### What the matrix shows

- **The composited MP4 row is now within 25 % of the video-only row on macOS and
  Debian** (240.6 vs 243.5, 193.1 vs 256.7), where the same comparison was 2.2×
  apart on Debian before the queued readback. Windows remains the host where the
  text layer costs most relative to its own ceiling (103.8 vs 134.7).
- **Speed and Quality are the same pipeline at different encoder settings**, so a
  row that moves with quality is an encoder cost: macOS 238.0 vs 236.6, Debian
  203.9 vs 198.5, Windows 104.8 vs 103.4. Nothing in the render path is paying for
  quality.
- **VP9 and FFV1 are software encoders on all three hosts** and are the slowest
  rows everywhere. Windows is far slower than the other two on the same fixture
  (10.8 vs 53.0 on macOS, 25.4 on Debian); the cause is not yet measured — the
  candidate is the build's thread count on that host — so this is recorded as an
  open gap, not a claim about the codec.
- **Decode is not the ceiling anywhere**: 1390–1487 fps (NV12) on macOS, 766.8 on
  Debian, 215.2 on Windows, against 104–257 fps for the full pipeline.
- **4K costs what its pixels cost**: 63.1 fps 4K-in/4K-out on macOS, 47.9 on
  Debian. A 4K source downscaled to 1080p is *not* cheaper on Debian (45.1 vs
  47.9) because the decode and the render work on the source grid; on macOS it is
  cheaper (106.7 vs 63.1).

### Render-ahead depth, swept

`OR_EXPORT_RENDER_AHEAD` was swept on the composited MP4 row with everything
else fixed. Depth 1–4 is inside the run-to-run spread on both hosts, so the
shipped default of 2 is not a bottleneck and a deeper queue would only hold more
memory:

| Depth | macOS M5 | Debian UHD 770 |
|---|---|---|
| 1 | 235.6 | 196.1 |
| 2 (default) | 236.1 | 198.0 |
| 3 | 235.4 | 192.9 |
| 4 | 235.8 | 196.0 |
| 6 | 239.8 | — |

## 2026-11-08 rows — where the pipeline actually waits

The 0.1.24 rows were taken with a per-stage trace so the slow stage could be
named instead of inferred. `OR_EXPORT_TRACE=1` times decode, compose, the NV12
readback and the encode hand-off inside the export job and prints one line per
stage when the job finishes; the medians below are from two traced runs of the
composited MP4+text row, 1920×1080, 300 frames, fixture SHA-256
`877f78da1fe16775ee2c11cf745a3ff6ffb78b4687fea3944b307a060c45ea52`, with the
full-pipeline FPS that the same build produces:

| Stage (median ms) | macOS M5 | Debian UHD 770 | Windows 120U |
| --- | --- | --- | --- |
| decode | 1.49–1.77 | 3.19–3.89 | 7.26–7.33 |
| compose | 1.62–2.21 | 0.97–1.19 | 0.99 |
| resolve (NV12 readback) | 0.46–1.52 | 0.85–0.86 | 2.23–2.24 |
| encode hand-off | 2.01–3.10 | 4.74–6.04 | 3.66–3.68 |
| full pipeline FPS | 223.5 | 210.0 | 104.6 |

Read the table as "which stage a faster machine would have to fix":

- **macOS and Debian are encoder-bound.** Both finish a frame faster than the
  encoder drains it, which is why the pipeline sits near the encoder ceiling
  (`OR_BENCH_MODE=encode`: 276.2 fps on macOS, 440.8 on Debian before the
  encoder work below). The readback is 0.5–1.5 ms and is not worth another
  thread — see the rejected experiments.
- **Windows is render-thread-bound, and the render thread is decoding.** The
  in-pipeline decode costs 7.3 ms against 4.8 ms for `OR_BENCH_MODE=decode`
  alone, i.e. the software decoder is contending with the Media Foundation
  encoder on a 2P+8E part. Splitting decode from composite into two threads is
  the next change that can move that host; it is not implemented, so the Windows
  row stays where it is.

### Readback experiments, measured and rejected

Both variants keep the queued conversion that shipped in the 2026-11-07 rows;
the question was whether the writer should still pay for it.

| Variant | macOS | Debian |
| --- | --- | --- |
| shipped (queued readback, resolve on the writer thread) | 219.9 / 223.8 / 212.4 | 190.8 / 204.7 / 198.4 |
| resolve on the render thread | 213.2 / 219.4 / 210.2 | 111.2 / 109.5 / 99.3 |
| dedicated resolver thread between render and writer | 214.1 / 223.5 / 216.1 / 217.4 | 195.9 / 198.2 / 203.8 / 198.4 |

The first is clearly wrong: blocking the render thread on the GPU stalls the
next frame's submission, and Debian loses half its throughput. The second is
free on paper — the writer should have been spending resolve+encode serially —
but measures identical to the shipped path, so the readback and the encode are
already overlapping somewhere the stage timers do not show. Both variants were
reverted rather than kept for their looks.

The other half of that hypothesis was upload cost. A wgpu probe
(`crates/or_render/tests/nv12_upload_cost.rs`, 1080p NV12) measured
`write_texture` with the tight 1920-byte row pitch at 0.39 ms on Debian and
0.55 ms on macOS, against 0.45 ms with 2048-byte padded rows and 3.18 ms for a
persistent buffer plus `copy_buffer_to_texture`. The row-chunked path is not the
Debian bottleneck, so no padded-upload change was made.

### Encoder work that shipped

Debian's encoder was leaving performance on the table on both counts below,
and both are guarded by a probe rather than a host check:

- **Submission depth.** `async_depth` defaults to 2 in the VAAPI wrapper, which
  lets the GPU idle between frames. Depth 4 raises the composited row from
  193.6 to ~198.4 fps; 8 and 16 add nothing back. The encoder now ships depth 4
  and `OR_VAAPI_ASYNC_DEPTH` re-measures another driver.
- **The low-power encoder.** Gen 12 and newer have a fixed-function VDENC path
  behind `low_power=1`. With it the same row runs 219.0–222.0 fps against
  200.8–203.7 without it. `vaapi_low_power_available()` opens a 64×64
  `h264_vaapi` encoder with the option and sends one frame, cached in a
  `OnceLock`, so a driver without VDENC never sees the option.
  `OR_VAAPI_OPTIONS=key=value,...` overrides any driver option for
  experiments.

Quality was checked before shipping it, because VDENC is a different encoder:

| Check (Debian, default profile) | `low_power=0` | `low_power=1` |
| --- | --- | --- |
| MP4 size, 120 frames with text | 4,906,719 B | 4,701,431 B |
| frame at 2.0 s vs source, PSNR / MAE | 25.39 dB / 7.462 | 25.30 dB / 7.565 |
| direct PSNR between the two encodes | — | 42.21 dB |

The app's own rate control keeps the two encodes perceptually identical; the
CLI at a fixed bitrate is less kind to VDENC (49.87 vs 45.72 dB), which is why
this ships as the encoder the app opens rather than as a general-purpose
recommendation.

### Before and after, same fixture and revision

| Row (300 frames, 3 reps, median FPS) | 552cd16b | 0.1.24 tree |
| --- | --- | --- |
| Debian, MP4 video-only | 256.3 | 274.8 (+7.2 %) |
| Debian, MP4 + text | 193.6 | 210.0 (+8.5 %) |
| macOS, MP4 video-only | 230.4 | 229.5 (flat) |
| macOS, MP4 + text | ~220 | 223.5 (flat) |
| Windows, MP4 video-only | 131.2 | 131.7 (flat) |
| Windows, MP4 + text | 104.2 | 104.6 (flat) |

### Decode-thread count

`OR_DECODE_THREADS` sets the decoder's frame-thread count instead of letting
FFmpeg pick; 0, the default, means auto. Forcing 2 costs about 10 % everywhere
(macOS 202.9, Debian 185.9, Windows 92.8) and 4 is inside the run-to-run spread
(macOS 223.5, Debian 202.9, Windows 105.1), so no default changed: the knob is a
diagnostic for a host whose decode is the bound, not a tuning win.

## Known limits

- The project rows below `97f4f25e` used `/tmp/or-bench/opaque.orproj`, a copy of
  a real project with its video clip opacity repaired to 100 %. With the stored
  opacity of 0.01 % the same project exports black at 178.9 fps, and the editor
  never warns about that.
- The Debian host composites on an Intel UHD 770 through Vulkan and encodes
  through `h264_vaapi`, so its rows describe that integrated device; they say
  nothing about an NVIDIA or AMD machine. Its text row is now explained: the
  composited path waits 13–14 ms per 1080p frame in the NV12 readback, while the
  Windows host pays a smaller readback cost on a different driver.
- Each host reports the adapter that served the benchmark
  (`OR_EXPORT_BENCH_ADAPTER`), so a row can be attributed to a device instead of
  assumed: macOS prints `Apple M5 (, Metal)`, Debian prints the Intel UHD 770 /
  Vulkan line above, and Windows prints `Intel(R) Graphics (Intel Corporation,
  Vulkan)` — so wgpu picked Vulkan on this Windows host rather than D3D12.
- Windows rows were taken on the Media Foundation encoder, not QSV or NVENC:
  the host has no QSV-capable display driver and no NVIDIA device. The candidate
  list still prefers `h264_nvenc` then `h264_qsv` when they exist.
- WebM and lossless are CPU-bound on every host: the encoders are software
  (libvpx VP9, FFV1) and neither takes a GPU frame. Windows WebM at 9.4 fps is
  roughly what its twelve threads buy next to Debian's twenty, not a missing
  encoder; its MP4 row still uses Media Foundation.
- `OR_BENCH_MODE=encode` measures the writer alone with blank NV12 frames. It is
  an encoder ceiling, not an export row; full-pipeline rows leave `OR_BENCH_MODE`
  unset.
- Rows are taken against the prefix each host links, which the Linux and Windows
  hosts now rebuild from the repository scripts instead of a hand-made prefix.

## 2026-11-08 rows — every profile's encoder, and the 4K stage split

Same ignored benchmark, same machine (`Apple M5 (, Metal)`), `--release`, idle,
`OR_BENCH_SOURCE=/tmp/or-bench/bench4k.mp4` where a row says 4K. The 4K fixture
is `testsrc2` 3840×2160 at `30/1`, 8 s, H.264 `yuv420p`.

Two rows did not exist before because `OR_BENCH_MODE=encode` always handed the
writer an NV12 frame, and the VP9 and FFV1 writers reject NV12 (they encode the
rendered RGBA frame). `FfmpegExportWriter::accepts_nv12()` now answers that
question for the harness and the preview path, so `encode-only` covers every
profile with the frame shape it really receives.

Encoder ceiling at 1080p (`OR_BENCH_MODE=encode`, 300 frames for MP4, 120 for
the software codecs, 64×48-free blank frame of the output size):

| Profile | Encoder | fps |
|---|---|---|
| MP4 H.264 (Quality) | `h264_videotoolbox` | 283.5 / 283.6 |
| WebM VP9/Opus | libvpx `libvpx-vp9` | 132.1 |
| Matroska FFV1/PCM | `ffv1` | 81.3 |

4K (3840×2160) stage split, 120 frames unless noted:

| Row | fps |
|---|---|
| 4K full pipeline, MP4 | 65.0 / 65.5 |
| 4K source into 1080p, full pipeline (200 frames) | 108.1 |
| 4K render only | 385.1 |
| 4K decode only (240 frames) | 112.1 |
| 4K encode only, MP4 | 75.2 / 75.1 |

The same rows on the other two hosts, same fixture and revision
(`b5b25949`), same commands:

Debian 13, Intel UHD 770 (`Intel(R) UHD Graphics 770 (ADL-S GT1)`, Intel
open-source Mesa driver, Vulkan, `h264_vaapi`):

| Row | fps |
|---|---|
| 4K full pipeline, MP4 | 66.0 / 67.0 |
| 4K source into 1080p, full pipeline | 47.0 |
| 4K render only | 130.6 |
| 4K decode only | 65.8 |
| 4K encode only, MP4 | 97.5 |
| 1080p encode only, WebM | 58.3 |

Windows 11, Intel Graphics (`Intel(R) Graphics (Intel Corporation, Vulkan)`,
Media Foundation):

| Row | fps |
|---|---|
| 4K full pipeline, MP4 | 29.0 / 30.2 |
| 4K source into 1080p, full pipeline | 20.6 |
| 4K render only | 50.0 |
| 4K decode only | 18.8 |
| 4K encode only, MP4 | 64.5 |
| 1080p encode only, MP4 | 269.8 |
| 1080p encode only, WebM | 27.9 |
| 1080p encode only, FFV1 | 18.9 |

The first attempt at these rows measured nothing: the harness skipped the whole
test whenever the fixture was absent, even for `encode`, which never opens it.
The row is now fixture-free, so the numbers above are the first measurement of
the Windows encoders on this host rather than an inherited claim.

### The 4K wall is a different stage on each host

| Host | 4K decode | 4K encode | 4K full |
|---|---|---|---|
| macOS M5 | 112.1 | 75.2 | 65.3 |
| Debian UHD 770 | 65.8 | 97.5 | 66.5 |
| Windows Intel Graphics | 18.8 | 64.5 | 29.6 |

macOS is encoder-bound (75 against a 112 decode), Debian is decode-bound (65.8
against 97.5), and Windows is decode-bound by a wide margin (18.8 against 64.5),
which is why its full row lands at 29.6 — near its decode ceiling, not its
encoder. A single "the GPU encodes at N fps" claim would therefore be wrong on
two of the three hosts: what to make faster at 4K depends on which stage the
machine actually hits first, and the Automatic plan measures the stages rather
than assuming one.

### The downscale row is slower on both Intel hosts

4K into 1080p is **faster** than 4K into 4K on macOS (108.1 vs 65.3) and
**slower** on both Intel hosts (Debian 47.0 vs 66.5, Windows 20.6 vs 29.6). The
explanation the row supports: Debian's 4K decode ceiling is 65.8 fps and its 4K
row reaches 66.0, so the 1:1 path is decode-bound and adds no scaling work,
while the 1080p row pays a 4K→1080p scale that the 1:1 path never runs. That is
consistent with the copy-free NV12 handoff documented above (no CPU colour
conversion on the 1:1 path). It has not been profiled, so it stays a hypothesis;
the measured fact is that a smaller output is not cheaper on these two hosts.

### What the 4K rows show

- **At 4K the hardware H.264 encoder is the ceiling, not the renderer.** The
  pipeline reaches 65 fps against a 75 fps encoder and a 385 fps renderer, so
  the renderer is never the reason a 4K export is slow on this host; cutting
  render work cannot buy more than a few percent here.
- **Decode is the second wall at 4K** (112 fps): a 4K clip with several layers
  would hit decode before it hits composition. The decode path is already the
  measured software decoder, which the Automatic plan chooses on macOS.
- The same fixture into 1080p runs at 108.1 fps, so a 4K source does not make a
  1080p export slow — the output size decides.
- WebM is 2.1× and FFV1 3.5× more expensive to encode than the hardware H.264
  path at 1080p, which is the measured reason the Automatic plan starts a file
  on MP4 and leaves VP9/FFV1 to the intent tiles that ask for them.

## 2026-11-09 — three hosts at one revision, and the two open questions closed

Every row below was measured at revision `118fe99d` on all three hosts, on the
canonical fixtures, three runs per row, with the commands in
`docs/operations/local-lab.md`. The table prints the median of the three. The
fixtures are the recorded ones, not fresh encodes:

| Fixture | Bytes | SHA-256 |
|---|---|---|
| `bench1080.mp4` | 11,341,971 | `877f78da1fe16775ee2c11cf745a3ff6ffb78b4687fea3944b307a060c45ea52` |
| `bench4k.mp4` | 19,888,977 | `c0185f8e883414dcc5147b6bdcf270d93ca5c1983ef14b186b1aa5718923aa33` |

Hosts: macOS Apple M5 (Metal); Debian Intel i5-13500T, 20 logical processors,
Intel UHD Graphics 770 over the open-source Mesa driver and Vulkan; Windows 11,
Intel Core 5 120U, 12 logical processors, `Intel(R) Graphics` over Vulkan with
the Media Foundation encoder.

### 1080p, 300 frames

| Row | macOS M5 | Debian UHD 770 | Windows Intel Graphics |
|---|---|---|---|
| Full pipeline, MP4 H.264 | 230.2 | 281.1 | 132.9 |
| Full pipeline, MP4 + text | 219.9 | 215.4 | 104.3 |
| Render only | 114.2 | 85.2 | 50.5 |
| Render only + text | 113.8 | 96.4 | 56.0 |
| Decode only, NV12 | 692.3 | 763.1 | 210.2 |
| Encode only, MP4 | 276.3 | 384.3 | 254.6 |
| Encode only, WebM VP9 | 71.5 | 58.9 | 30.2 |
| Encode only, FFV1 | 43.5 | 49.4 | 18.7 |
| Full pipeline, WebM VP9, 90 frames | 25.0 | 24.8 | 13.9 |
| Full pipeline, FFV1, 90 frames | 29.2 | 33.1 | 14.7 |

### 4K source, 120 frames

The output size is part of the row this time: a row without
`OR_BENCH_OUT_W/H=3840/2160` measures a 1080p output and is not a 4K row.

| Row | macOS M5 | Debian UHD 770 | Windows Intel Graphics |
|---|---|---|---|
| Full pipeline, 3840x2160 output | 61.0 | 67.5 | 29.3 |
| Render only, 3840x2160 output | 104.5 | 134.7 | 49.4 |
| Full pipeline, 1920x1080 output | 45.9 | 45.8 | 21.8 |
| Render only, 1920x1080 output | 47.1 | 48.8 | 25.9 |
| Decode only, 3840x2160 output | 95.9 | 128.0 | 49.4 |
| Decode only, 1920x1080 output | 48.9 | 49.0 | 25.8 |
| Encode only, MP4 at 3840x2160 | 72.6 | 96.9 | 53.8 |
| Full pipeline, 3840x2160 + text | 58.6 | 52.1 | 23.1 |

### Closed: the 4K→1080p row is slower because FFmpeg scales inside decode

The earlier hypothesis on this page was that the 1080p row pays for a scale the
1:1 row never runs, while the 1:1 row is decode-bound. The stage rows confirm
the scale and put it in the decoder, not in the compositor:

| Decode-only row, same fixture, same decode | macOS M5 | Debian UHD 770 | Windows Intel Graphics |
|---|---|---|---|
| Decoded to 3840x2160 NV12 | 95.9 | 128.0 | 49.4 |
| Decoded to 1920x1080 NV12 | 48.9 | 49.0 | 25.8 |
| Cost of the scale per frame | 10.0 ms | 12.6 ms | 18.6 ms |

Nothing else differs between those two rows: same file, same decoder, same
frame count, only the requested output size. Rendering is not the cause either,
because the render-only rows move the other way (4K output is the slower one).
The mechanism is in the code: `crates/or_app_bridge/src/preview.rs` passes the
output size into decode whenever the clip covers the canvas
(`let nv12_size = fixed_size.filter(|_| clip_covers_output(clip));`), and
`decode_video_frame_nv12` hands that size to `DecodeOutput::Nv12 { width,
height }`, so `or_media` asks FFmpeg to scale during decode. The 1:1 case takes
`direct_video_clip_at`, which requires matching source dimensions and never
scales. The comment beside the direct path already says the scaling is
intentional ("The NV12 direct path scales while decoding, so it can serve any
source size"), so this is a measured cost of a documented design, not a bug.

What it would buy: decoding native and letting the compositor scale would
remove 10–19 ms of CPU per frame on every 4K→1080p export, which is 10–19% of
the 4K full-pipeline budget on Debian and macOS and closer to 40% on Windows.
It is **not implemented**: it changes the visual path (one resampler instead of
another) and needs a frame-level comparison of both outputs before the numbers
are allowed to change. The row to watch after such a change is
`4k-to1080-full` against `4k-full-4kout`.

### Closed: the Windows WebM row is per-frame handoff, not an encoder defect

The earlier note said Windows WebM was 10.8 fps and guessed at thread count.
Measuring the encoder on its own answers it:

| Row | Debian UHD 770 (20 threads) | Windows Intel Graphics (12 threads) |
|---|---|---|
| Encode only, VP9 | 58.9 | 30.2 |
| Full pipeline, VP9 | 24.8 | 13.9 |
| Full / encoder ceiling | 0.42 | 0.46 |

The two hosts spend the same fraction of their encoder budget on the same
pipeline, and Windows' lower absolute rate tracks its lower thread count and
slower encoder. There is no separate Windows defect to fix; the VP9 pipeline is
bounded by the same handoff on both hosts, and the encoder is the smaller half
of it.

### Corrections to earlier rows on this page

- The macOS 4K decode ceiling measured 95.9 fps here; the 112.1 above is the
  same measurement class from an earlier run, so the two differ by run-to-run
  spread rather than by a regression.
- The claim that 4K into 1080p is *faster* than 4K into 4K on macOS (108.1 vs
  65.3) does **not** reproduce at this revision: the composited rows are 58.6
  (4K output) against 43.1 (1080p output) in the same session. The earlier pair
  compared a 1080p row against a 4K row taken under different conditions. The
  macOS decode rows behave like the Intel hosts' now: 95.9 against 48.9, the
  same scale cost. Treat the old macOS pair as superseded.
- Stage rows (`OR_BENCH_MODE=decode` / `render`) resolve every frame
  synchronously instead of through the export worker, so they can read *slower*
  than the full pipeline that does the same work (Debian 4K decode 128.0 against
  a 67.5 full row). They attribute cost; they are not reachable ceilings.

## 2026-11-10 rows — the owner's project on all three hosts

Workload: the owner's real project (`/Users/meomeo/Movies/13.orproj`, copied to
each host with the same media), 9000 frames at 30/1, canvas 1920x1080, profile
Quality unless a row says otherwise. Per host:

```bash
OR_PROJECT_BENCH=<project> OR_PROJECT_BENCH_PROFILE=mp4 \
  cargo test -p or_app_bridge --lib export_project_benchmark -- \
  --ignored --nocapture
```

| Format | macOS M5 (VideoToolbox) | Debian UHD 770 (VAAPI) | Windows Intel Graphics (MF) |
|---|---|---|---|
| MP4 H.264/AAC, Quality | 89.9 fps (100 s) | 77.3 fps (116 s) | 33.3 fps (270 s) |
| WebM VP9/Opus, Quality | 12.7 fps (706 s) | 13.7 fps (657 s) | 6.3 fps (1424 s) |
| WebM VP9/Opus, Speed | 14.4 fps (625 s) | 15.7 fps (575 s) | 6.7 fps (1349 s) |
| FFV1/PCM in MKV, Quality | 13.0 fps (693 s) | 14.6 fps (618 s) | 5.9 fps (1529 s) |

Each host exported the same 9000 frames (`frames=9000 video=34 text=194
audio=93` on every row), so the rows are comparable.

The Speed row is the same VP9 profile with a faster preset, and it buys far
less than the preset's name suggests: +13% on macOS, +15% on Debian and +6% on
Windows. That is the clearest evidence that VP9 on these hosts is not waiting
for the encoder's deadline — the per-frame pipeline around it is the floor, and
on Windows that floor is the documented decode cost (27.3 ms of a 150 ms
frame). The encoder that ran is the
one the host's plan picked: `h264_videotoolbox` on macOS, `h264_vaapi` on
Debian, and `H264 Encoder MFT` on Windows (`[h264_mf @ …] MFT name: 'H264
Encoder MFT'`).

The rows below are the traced runs (`OR_EXPORT_TRACE=1`), which is also where
the stage medians come from. The untraced MP4 rows ranged 89.9–121.4 fps on
macOS and 33.2–33.3 on Windows across sessions; the spread is host load, not a
code change, so each table row names the run it came from.

### What each format is actually bounded by

Per-frame median cost of each export stage, `OR_EXPORT_TRACE=1`, same project
and rows as the table above (milliseconds; `sum` is the four medians added, and
`frame` is the measured wall time per frame = 1000 / fps):

| Row | decode | compose | resolve | encode | sum | frame | stage sum ÷ frame |
|---|---|---|---|---|---|---|---|
| macOS MP4 | 5.56 | 0.68 | 0.08 | 0.33 | 6.65 | 8.24 | 0.81 |
| Debian MP4 | 10.97 | 1.14 | 1.63 | 2.33 | 16.07 | 12.93 | 1.24 |
| Windows MP4 | 27.28 | 1.34 | 2.07 | 3.20 | 33.89 | 30.12 | 1.13 |
| macOS WebM | 6.61 | 3.41 | 0.00 | 34.62 | 44.64 | 76.34 | 0.58 |
| Debian WebM | 11.48 | 13.73 | 0.00 | 45.57 | 70.78 | 72.99 | 0.97 |
| Windows WebM | 28.59 | 7.37 | 0.00 | 94.65 | 130.61 | 158.73 | 0.82 |
| macOS FFV1 | 6.06 | 3.24 | 0.00 | 35.84 | 45.14 | 75.76 | 0.60 |
| Debian FFV1 | 10.78 | 13.61 | 0.00 | 42.40 | 66.79 | 68.49 | 0.98 |
| Windows FFV1 | 23.20 | 7.58 | 0.00 | 112.28 | 143.06 | 175.44 | 0.82 |

Ratios above 1 are stages that overlap with each other (MP4 decode and compose
run in different workers); ratios below 1 mean work the four clocks do not
cover — audio, the NV12→YUV conversion the writer does, or queueing between
stages.

**MP4 is decode-bound on every host, and the encoder is never the limit.** The
hardware encoders cost 0.33 ms (VideoToolbox), 2.33 ms (VAAPI) and 3.20 ms (MF)
per frame — 4–11% of the frame. Decode is 5.56 / 10.97 / 27.28 ms, and the
Windows row at 30.1 ms per frame is 90% of its decode alone (27.3 ms ⇒ 36.6 fps
ceiling against the measured 33.2). The earlier guess that Windows lost MP4
because it opened a software MFT was wrong: the encoder is fast, the decoder is
what this VM lacks. An encoder change on any host buys at most 11%.

**WebM VP9 is encoder-bound on Debian and Windows, and overhead-bound on
macOS.** Debian spends 45.6 ms of a 73.0 ms frame in VP9 and Windows 94.7 of
158.7, so those two rows move with the encoder. macOS spends 34.6 ms in VP9 out
of 76.3 — and the four stages add up to only 44.6 ms, so 32 ms per frame happens
outside them. That is why macOS, whose decode and encode are 2–3× faster than
Debian's, still lands at 13.1 fps against Debian's 13.7: its WebM path pays
somewhere the stage clocks do not see.

**FFV1 is encoder-bound on Debian and Windows; macOS is again overhead-bound.**
Debian spends 42.4 ms in FFV1 (62% of the frame) and 13.6 ms compositing — the same
13.6 ms the VP9 row pays, against 1.1 ms on the MP4 row. macOS spends 35.8 ms of
a 75.8 ms frame in FFV1 and its four stages cover 60%, the same ~30 ms
per-frame gap its WebM row shows. Windows spends 112.3 ms of 175.4 ms in FFV1
(64%) — the software encoder on this VM, not the pipeline, sets that row. The compose difference between MP4 and the
other two formats on the same host and clip set (1.1 against 13.6 ms on Debian,
1.3 against 7.4 on Windows, 0.7 against 3.2 on macOS) is the single largest
unexplained cost this measurement found.

### Improving each host, in order of size

None of this is implemented; each item names the measurement that would settle
it, because the cause is only partly attributed above.

- **macOS, WebM and FFV1: find the ~30 ms.** The stage clocks cover 58% of the
  WebM frame and 60% of the FFV1 frame — the same gap in both, so it is one
  cost on this host and not a VP9 quirk. The
  next measurement is to timestamp the audio encode and the packet write for one
  second of export, or export the same project with the audio track muted — if
  the muted row gains ~30 ms per frame, the cost is the audio path; if not, it is
  the writer or the cross-thread handoff. Expected gain if found: up to 1.6× on
  WebM (13.1 → ~20 fps), and it may also apply to FFV1.
- **All hosts, WebM/FFV1: the 13.6 ms compose.** MP4's compose is 1.1 ms on the
  same machine and clips. A likely cause is the NV12→YUV420 conversion the
  VP9/FFV1 writers need, which the MP4 path does not, but that is a hypothesis:
  the measurement is to time the conversion alone in a probe binary.
- **Windows: decode, not the encoder.** 27–29 ms per frame against Debian's 11.
  The next step is to check which decoder and thread count `or_media` opens on
  this host and whether D3D11VA is reachable from the VM; the 2026-11-07 probe
  measured D3D11VA+download slower than software on this host, so the lever is
  likely decoder threading or a smaller decode (the project's sources are
  1920×1080, so no scale is available to save).
- **Debian: VP9 and FFV1 threads, then the compose term.** The encoder is the
  wall (45.6 and 42.4 ms); the encoder-only ceiling of 58.9 fps for VP9 says the
  pipeline, not the encoder, is why the row is 13.7 rather than higher — so
  first remove the 13.6 ms compose, then re-measure.
- **VideoToolbox, VAAPI and MF hardware decode stay off.** The 2026-11-06 and
  2026-11-07 probes measured hardware decode 5–18% slower with the copy-back
  this pipeline needs. Decode cost here is a CPU decode of 34 clips at 1080p; the
  cheaper path is fewer decodes (cache, repeated stills), not a different
  decoder.

## 2026-11-10 performance pass — the copies and the cores

Same workload as the rows above (9000 frames of the owner's project, 1920×1080,
Quality), plus a writer-only bench that takes the pipeline out of the picture:
`OR_BENCH_MODE=encode OR_BENCH_FRAMES=600 OR_BENCH_PROFILE=mkv|webm cargo test -q
-p or_app_bridge --lib export_media_benchmark -- --ignored --nocapture` (600
synthetic 1920×1080 frames, encoder only).

All three hosts are real hardware. macOS is a `Mac17,3` (Apple M5, 16 GB);
Debian is bare metal (`systemd-detect-virt` answers `none`) on an i5-13500T with
an Intel iGPU; Windows is an HP Pavilion x360 14-ek2xxx with a Core 5 120U —
earlier notes called it a VM because `HYPERVISOR_PRESENT` is true, but that is
VBS (Virtualization-based security) being on, not a virtual machine.

### Encoder stage, 600 frames

| Host | FFV1 before | FFV1 after | Ratio | VP9 before | VP9 after | Ratio |
| --- | --- | --- | --- | --- | --- | --- |
| macOS M5 | 30.192 s (19.9 fps) | 20.033 s (30.0 fps) | 1.51× | 24.063 s (24.9 fps) | 7.714 s (77.8 fps) | 3.12× |
| Debian i5-13500T | 23.347 s (25.7 fps) | 12.420 s (48.3 fps) | 1.88× | 21.570 s (27.8 fps) | 10.018 s (59.9 fps) | 2.15× |
| Windows Core 5 120U | 63.403 s (9.5 fps) | 33.392 s (18.0 fps) | 1.90× | 52.500 s (11.4 fps) | 22.382 s (26.8 fps) | 2.35× |

### Whole-project rows

| Row | Before | After | Ratio |
| --- | --- | --- | --- |
| macOS FFV1/PCM | 1048.157 s (8.6 fps) | 918.826 s (9.8 fps) | 1.14× |
| macOS WebM VP9/Opus | 684.898 s (13.1 fps) | 832.923 s (10.8 fps) | not comparable — the before row ran on an idle machine and the after row on a loaded one |
| Debian WebM VP9/Opus | 656.892 s (13.7 fps) | 520.732 s (17.3 fps) | 1.26× |
| Debian FFV1/PCM | 618.359 s (14.6 fps) | 485.138 s (18.6 fps) | 1.27× |
| Debian MP4 H.264/AAC | 116.382 s (77.3 fps) | 121.915 s (73.8 fps) | unchanged within noise — the MP4 row already went through the GPU NV12 path, which none of these edits touched |
| Windows WebM VP9/Opus | 1423.820 s (6.3 fps) | 1289.728 s (7.0 fps) | 1.10× |
| Windows FFV1/PCM | 1528.858 s (5.9 fps) | 1344.267 s (6.7 fps) | 1.14× |
| Windows MP4 H.264/AAC | 270.111 s (33.3 fps) | 270.410 s (33.3 fps) | unchanged — the NV12 path was not touched |

The byte counts are identical on both sides of every pair (`528705520` and
`528607450` for FFV1, `15361141` / `15363822` / `15363818` for WebM, `52455422`
and `40775201` for MP4), so none of this bought speed by changing what the
encoder wrote: FFV1 slice threading is bit-exact and the VP9 tiles did not move
a byte.

The Windows MP4 row was measured twice. The first reading, taken straight after
the 22-minute FFV1 row, was `313.237 s (28.7 fps)`; the same row on a machine
left idle for five minutes read `270.410 s (33.3 fps)`, against `270.111 s`
before the change. That is thermal state on a thin laptop, not a regression: the
MP4 export never enters the code this pass changed.

### What made the difference

- **The per-pixel swap.** `write_video_frame` reversed every pixel of every BGRA
  frame before handing it to swscale, in Rust, on the writer thread. swscale
  reads RGBA perfectly well, so the packed input frame is now RGBA and the swap
  is gone. FFV1 cannot take RGBA in this build (`Specified pixel format rgba is
  not supported by the ffv1 encoder`), so that branch keeps BGRA and repacks one
  masked 32-bit word per pixel instead of four byte reads and writes.
- **FFV1 had no threads.** The FFV1 encoder was opened with no options at all;
  it now gets `threads` (up to 8) and `thread_type=slice`.
- **VP9 had row threads and no rows split.** `row-mt 1` was set but libvpx
  defaults to one tile, so the row workers shared it. `tile-columns`/`tile-rows`
  now follow the size and the quality preference.
- **One frame copy less.** `OffscreenReadback::into_pixels` hands the buffer over
  instead of copying it, and the export asks the writer `accepts_nv12()` instead
  of assuming only MP4 wants GPU planes.
- **Not shipped:** de-interleaving NV12 into I420 by hand so the VP9 encoder
  could take GPU planes. Measured at 26.205 s per 600 frames against 7.714 s, so
  the split cost more than the swscale conversion it replaced;
  `the_encoders_that_read_gpu_planes_accept_nv12_frames` in
  `crates/or_media/tests/software_export.rs` records that answer.

### The frame is accounted for now

The trace gained `render` (the whole render call), `wait` (how long the writer
blocks on the next frame), `audio`, `frame` and `convert`, and every row now
prints a mean as well as a median — the medians were hiding the tail.

| Row | Frame mean | wait | encode | audio | render mean (median / p95) |
| --- | --- | --- | --- | --- | --- |
| macOS WebM | 92.435 | 59.291 | 21.722 | 11.417 | 78.188 (13.935 / 118.744) |
| Debian WebM | 57.776 | 27.460 | 26.436 | 3.871 | 53.410 (24.759 / 73.461) |
| Windows WebM | 142.628 | 70.627 | 63.626 | 8.360 | 126.848 (54.266 / 168.295) |
| Windows FFV1 | 148.748 | 67.384 | 73.434 | 7.917 | 125.842 (55.058 / 177.765) |

The Windows rows split it too, and that is the answer the 2026-11-09 rows were
missing: decode 49.696 and compose 9.230 mean against a 126.848 ms render call on
WebM, and 49.960 / 8.517 against 125.842 on FFV1 — the decode is the largest
single named stage on that host, and the render call is the thing the writer
waits for. The Debian run kept its decode and compose rows, which splits the
53.4 ms render call further: decode 15.977, compose 12.139, and 25.3 ms that
neither timer covers. On this project the compose window also rasterizes 194 text layers, so
part of that 12.1 is text and not the composite. The 25.3 ms between the compose
record and the `Presentation` return is the one number in this table nobody has
an instrument for yet: the next measurement is a timer around the readback and
the texture upload inside `or_render`, not another guess.

**Tried and not shipped: queueing the packed readback.** The obvious next move
was to make the RGBA readback behave like the NV12 one — submit the copy, resolve
it on the writer thread — so the 8.3 MB-per-frame readback would overlap the next
frame's decode. It was implemented (`composite_layers_pending`, a
`PendingRgbaPixels` that resolves instead of blocking) and measured on the same
WebM row: `879.776 s (10.2 fps)`, frame mean 97.628 ms against 92.435 ms, and the
writer's wait did not move at all (61.154 against 59.291 ms mean). That is the
answer: the readback is not the tail. The writer waits for the whole render call,
and the cost sits inside it before the readback. The change was reverted rather
than kept for looking plausible.

`frame = wait + encode + audio`, and the writer is idle only because the render
call has not finished. So the export is now bounded by the render call, whose
mean is six times its median on macOS: the cost is a tail, not a steady per-frame
price. The next lever is that tail (the 8.3 MB packed readback per frame running
next to a busy encoder), not the encoders and not the audio: the audio
pre-decode is 93 clips and 223.9 MB in 0.64 s on Debian and 1.24 s on Windows.

This closes the macOS "find the ~30 ms" question from the section above: it was
the writer blocked on the render thread plus the audio block, both now measured.
What remains open from that list is the Windows decode cost and this render tail.

## 2026-11-10 second pass — inside the render call, and the planes an RGB source never wanted

Same workload (the owner's project, `/Users/meomeo/Movies/13.orproj`, 1920×1080,
Quality) but this time with timers *inside* `or_render`, so the render call that
the 2026-11-10 pass left as one number is split into the stages it is made of.
The project is now `sha256
baba6bf704ff7451cc35252616f07380611271b0f3645f58cd2e37d9c89b97b7`, 9142 frames
(304.7 s at 30 fps), 94 assets: 34 FFV1 1920×1080 files whose pixels are
`bgra`, 59 PCM WAV files and one PNG. Its media manifest hashes to
`4bdbc9a9c85f9a439bdb9f3a7b1e9e42c7134064aa919e800ab7a68d16dc52da`.

### The instrumentation that answered it

`crates/or_render/src/trace.rs` is a counters-and-histograms sink, off unless
`OR_RENDER_TRACE=1`: `record(name, Duration)`, `record_at(name, Option<Instant>)`,
`count(name, n)` and, for a per-frame view, `begin_frame(index)` / `end_frame(total)`
which keep the twelve slowest frames with each stage's offset and duration.
Nothing is printed per frame; the report is one block at the end of the export.
It is placed around readback (`rb_alloc`, `rb_copy_submit`, `rb_gpu_wait`,
`rb_repack`), NV12 conversion (`nv12_begin`, `nv12_gpu_wait`, `nv12_repack`),
layer upload and draw (`compose_upload`, `compose_draw`), the target checkout,
the active-layer scan, the text scan and raster, the renderer's first call, and
every render-loop and writer-loop iteration (including the drop after the frame
is written). `ExportStageTrace` now prints `p99` and `max` besides
median/p95/mean, because a mean six times its median is a tail and the tail is
the thing being chased.

**Two rows in this document were artefacts of the tooling, and the retractions
matter more than the wins.**

1. `OR_PROJECT_BENCH_FRAMES` truncated the video but not the audio: the trailing
   `write_export_audio_until(..., total_audio_frames)` kept encoding to the end of
   the 304.7 s timeline, so every short row carried 12–14 s of AAC encode in its
   tail (60 frames: 14.085 s of tail against 1.03 s of render loop). The bound is
   now the exported frame count's own time, and a 60-frame row went from 16.586 s
   to 2.047 s. Any short row taken before this fix is inflated by that tail.
2. The 79 ms "per-pixel RGBA copy" found in `make_video_frame` is real in a debug
   build and worth 18× there, but in release LLVM already handles the loop: the
   A/B on the same binary (`OR_RGBA_SLOW_COPY`, 600 frames of the real project)
   read 30.493 s fast against 30.074 s slow. The row-copy version is kept because
   it is simpler and it makes debug runs usable, **not** as a speed-up.
   Likewise the 11–19 s first-frame stall in `renderer()` was wgpu-hal adapter
   enumeration in a debug build (`probe enumerate metal 9.34 s` against 24.27 ms
   in release); in release the whole device setup costs 14.3 + 2.0 + 1.1 ms and
   the stall does not exist.

### The fix: a packed RGB source does not want planes

`render_with_size` asked the decoder for NV12 whenever a clip covered the canvas,
whatever the export target. For a packed target (WebM/VP9, FFV1, preview) that
meant a BGRA→NV12 swscale pass per frame (~10 ms at 1080p) so the compositor
could convert it straight back to RGB — and for the lossless FFV1 profile it also
subsampled chroma the source never had, so "lossless" was not.

The choice now follows both the target and the source format: an NV12 export
still gets planes (the encoder takes them untouched), a packed export gets RGBA
for a packed-RGB source, and a source that is already YUV keeps the plane path
because converting *those* frames to NV12 is nearly free while RGBA would cost a
scaler pass and a triple-size upload. The source's format is read once, while the
program loads, from the project's own media metadata
(`MediaStreamMetadata::Video::pixel_format()`, `bgra` here) into a `packed_rgb`
flag on `VideoClip`.

### Measured, macOS M5, release, 600 frames back-to-back

| Profile | Planes | RGBA | Ratio | Bytes written |
| --- | --- | --- | --- | --- |
| FFV1/PCM (`mkv`) | 15.262 s (39.3 fps) | 9.349 s (64.2 fps) | 1.63× | 33 339 772 → 28 603 524 |
| FFV1/PCM, repeat | 16.199 s (37.0 fps) | 11.011 s (54.5 fps) | 1.47× | same pair |
| WebM VP9/Opus | 28.073 s (21.4 fps) | 23.881 s (25.1 fps) | 1.18× | 997 762 → 1 001 684 |
| WebM VP9/Opus, repeat | 23.301 s (25.7 fps) | 23.454 s (25.6 fps) | unchanged | same pair |
| MP4 H.264/AAC | 7.186 s (83.5 fps) | 8.684 s (69.1 fps) | **0.83× — planes kept** | 2 864 409 vs 2 916 427 |

The FFV1 row is the one that pays: the render thread stops doing a swscale pass,
and the encoder stops compressing chroma noise that 4:2:0 upsampling invented, so
the file is 14 % smaller as well. WebM is writer-bound (VP9 needs 34–36 ms per
frame against a 21 ms render), so it only gains when the host is idle enough for
the render thread to be the limit — its two pairs bracket that honestly.

MP4 is the row that says no: with RGBA layers the frame still has to become NV12
somewhere, and the GPU conversion plus the tripled upload costs more than the
CPU swscale it replaces (`composite 1.268 → 1.239` but `compose_upload 0.609 →
0.780` and `render 10.743 → 13.167` mean). Planes stay for an NV12 target, which
is also the only way the MP4 bytes stay identical (`2 864 409` on both sides).

Quality of the FFV1 change, frame at 10 s, old against new export: `PSNR y:79.26
u:52.80 v:54.86 average:55.46` with `/opt/homebrew/bin/ffmpeg` (the bundled build
has no `png` encoder and no `psnr` filter). Luma is untouched, chroma differs
exactly where a 4:2:0 round trip would put it — and the new file is the one that
kept the source's chroma.

### Whole-project rows after the fix (macOS)

| Row | Result | Frames | Notes |
| --- | --- | --- | --- |
| FFV1/PCM | 179.015 s (51.1 fps), 665 299 123 B | 9142 | was 918.826 s (9.8 fps) at 9000 frames in the pass above |
| MP4 H.264/AAC | 147.224 s (62.1 fps) | 9142 | a second run of the same binary read 132.721 s (68.9 fps) |

The FFV1 row is 5.1× the earlier one, but only part of that is this fix: the
earlier row also ran through the writer that the 2026-11-10 pass made thread-slice
capable. MP4 is unchanged by design; its two readings differ by 10 % on a host
whose `load average` sat at 4–6 from the desktop compositor and this session's own
GUI, which is the spread to keep in mind for every macOS row here.

### Stage split, FFV1 whole project (9142 frames, mean / median / p95)

| Stage | Mean | Median | p95 |
| --- | --- | --- | --- |
| `render` | 18.323 | 17.637 | 31.494 |
| `decode` (direct path, 1148 frames) | 6.821 | 4.848 | 16.843 |
| `composite` | 13.329 | 12.668 | 22.900 |
| `compose_upload` | 5.011 | 3.070 | 12.103 |
| `rb_gpu_wait` | 5.871 | 4.775 | 13.138 |
| `rb_repack` | 1.762 | 1.659 | 2.456 |
| `compose_draw` | 0.421 | 0.216 | 0.462 |
| `text_scan` (194 clips scanned per frame) | 0.050 | 0.038 | 0.057 |
| `text_raster` (7794 composite frames) | 0.158 | 0.002 | 0.004 |
| `writer_iteration` | 19.516 | 18.336 | 31.333 |
| `finish_writer` | 9.683 (once) | | |

Two results here close questions this document had left open. **Text is not a
cost**: scanning all 194 caption clips costs 0.05 ms, and rasterising costs
0.16 ms mean over the whole export because the glyph cache misses 13 times — the
project never has more than one caption on screen at a time, which is why the "194
text layers" phrasing was misleading. **The readback is not the tail**: the NV12
readback on the MP4 row waits 3.4 ms, and the packed readback on FFV1 waits
5.9 ms, while the frame as a whole takes 17–18 ms — the decoder and the texture
upload are ahead of it.

The remaining per-frame cost on FFV1 is one RGBA upload (5.0 ms mean, 3.1 ms
median) and one 8.3 MB readback (5.9 + 1.8 ms), against a writer that needs
19.5 ms. That writer is now the limit: FFV1 encodes 1080p RGB at ~13 ms per
frame on this host, and the pipeline no longer hides anything behind it.

## 2026-11-10 third pass — the same three hosts, measured in release, and the Windows build that was 10× slow

Everything below was measured on the **release** profile, which is the project's
stated convention (`docs/operations/local-lab.md`): the benchmark binary is built
with `cargo test -p or_app_bridge --release … --no-run` and run directly, not
through `cargo test`. Every number recorded before this pass was taken on a debug
build, and at least two of those readings were debug artefacts (see the
retractions). The project content is the same on all three machines: project
`13.orproj` sha256 `baba6bf704ff7451cc35252616f07380611271b0f3645f58cd2e37d9c89b97b7`,
94 media assets totalling 404 206 564 B, media manifest sha256
`997100617e6d3e2b7a91afe186c0c30490968a71d6983a4ff0d0700e193e9aa2`, remapped to
each host's copy with the paths as the only difference.

### Preview and playback, the measurement this document was missing

`preview_playback_benchmark` (`crates/or_app_bridge/src/preview.rs`) drives
`PreviewRuntime::tick` at the sequence rate for 20 s per pass, then measures seven
exact-target seeks and a scrub sweep. Frame pacing is the tick loop's own
cadence; presentation comes from `snapshot.playback.presented_time`.

| Host | Pass | fps | presented / expected | dropped | late ticks | tick p95 | seek mean | scrub p50 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| macOS M5 | cold-start | 29.97 | 600 / 600.6 | 0 | 1 | 15.25 ms | 51.7 ms | 61.5 ms |
| macOS M5 | warm-start | 29.97 | 600 / 600.1 | 0 | 0 | 15.02 ms | 51.7 ms | 61.5 ms |
| macOS M5 | warm-middle | 29.98 | 600 / 600.4 | 0 | 1 | 12.84 ms | 51.7 ms | 61.5 ms |
| Debian i5-13500T | cold-start | 29.82 | 597 / 600.6 | 3 | 3 | 22.58 ms | 90.2 ms | 76.2 ms |
| Debian i5-13500T | warm-start | 29.92 | 599 / 600.1 | 1 | 3 | 25.35 ms | 90.2 ms | 76.2 ms |
| Debian i5-13500T | warm-middle | 29.94 | 599 / 600.4 | 1 | 3 | 22.86 ms | 90.2 ms | 76.2 ms |
| Windows Core 5 120U | cold-start | 14.61 | 293 / 601.6 | 300 | 259 of 347 | 90.74 ms | 340.0 ms | 268.8 ms |
| Windows Core 5 120U | warm-start | 13.98 | 280 / 601.1 | 318 | 281 of 281 | 94.46 ms | 340.0 ms | 268.8 ms |
| Windows Core 5 120U | warm-middle | 13.72 | 275 / 601.4 | 323 | 276 of 276 | 88.25 ms | 340.0 ms | 268.8 ms |

macOS and Debian present every frame of the sequence and hold 30 fps; Windows runs
at **46 % of real time and drops half the frames**, which is the single largest
user-visible problem this pass found. Its render side shows why: `composite` 9.6 ms
mean and `rb_repack` 3.8 ms per frame, on top of a decoder that this document now
shows is ten times slower than it needs to be.

Debian's audio device is absent under headless Wayland, so every pass reports
`could not inspect audio output device` (1200 times) and audio continuity there is
**UNVERIFIED**, not passing. A null ALSA sink was tried and rejected: it consumes
samples instantly and the timeline races to `content_end` in 0.13 s, which is a
fake pass. Video pacing on Debian is still real, because the tick loop is what the
harness times.

### The Windows build is the Windows bottleneck

The FFmpeg install OR links on Windows (`C:\orb\tmp\ffmpeg-8.1.3-install`, MSVC
19.44, libavcodec 62.28.103) is configured with `--disable-asm`, and that flag is
in `FFMPEG_COMMON_CONFIGURE_ARGS` in `.github/workflows/platform-verification.yml`,
so every host's pinned build carries it. macOS survives it because Apple clang
auto-vectorises the C fallbacks; MSVC does not, and the same FFV1 `bgra` 1920×1080
frame costs:

| Measurement | Time per frame |
| --- | --- |
| OR inside the app, Windows, pinned build | 33.9 ms |
| `winget` FFmpeg on the same Windows box (GCC 16.2, SIMD enabled) | 7.5 ms plain, 5.1 ms with `format=rgba` |
| The same pinned sources rebuilt with `--enable-asm`, MSVC | 4.3 ms |
| macOS, same FFV1 file, inside the app | 1.3–2.1 ms |

Rebuilding those exact sources with `--enable-asm` (nasm from
`C:\msys64\clang64\bin`, `vcvars64.bat` from Build Tools 2022, the same
`--disable-everything` line, `--extra-cflags=-IC:/orb/tmp/zlib-1.3.2-install/include
-IC:/orb/tmp/ffmpeg-8.1.3/compat/stdbit`) and running the release binary against it
moved the 600-frame rows to:

| Row (600 frames, Windows) | Pinned no-asm build | `--enable-asm` build |
| --- | --- | --- |
| MP4 H.264/AAC | 41.095 s (14.6 fps) | **16.789 s (35.7 fps)** |
| FFV1/PCM | 26.619 s (22.5 fps) | 26.545 s (22.6 fps) |
| WebM VP9/Opus | 65.028 s (9.2 fps) | 41.202 s (14.6 fps) |

MP4 gains 2.4× and WebM 1.6×. FFV1 does not move because its writer (`encode`
36.8 ms) and per-frame frame materialisation, not decoding, are its limit. The
MP4 row is also the evidence that the 2026-11-09 measurement of Windows MP4 at
`decode 27.3 ms` was taken on a build without the audio-tail fix and before the
planes rule, so the "regression" this pass chased at first was never a regression
in the code.

**Recommendation, not applied:** add `--enable-asm` to the Windows lane of the
build script (and install nasm on that lane), or build the Windows FFmpeg with
clang-cl. It is a build-configuration change with a 2.4× effect on the row a
Windows user exports most, and it cannot be validated from this host because the
artifact is produced by CI.

### What a Windows frame is made of now

With the asm build, one 1080p FFV1 frame inside the app costs (median):
`make 9.39 ms` (swscale BGRA→RGBA 2.15 ms plus the row copy 2.12 ms), `duplicate
4.30 ms` (a second full 8.3 MB copy in `VideoFrame::duplicate`), `receive 0.001 ms`
and `packet read 0.09 ms`. Two avoidable copies of the frame, not the decoder, are
what is left. `FrameLease` already exposes `software_bytes_shared()` and a private
`shared_software_copy()` that clones the `Arc` instead of the bytes, so the next
step is to let `VideoFrame::duplicate` share the lease (and stop charging the
decode budget twice for one buffer) — a ~13 ms per frame opportunity on a host
whose preview needs 33 ms.

### Sharing the decoded frame instead of copying it

The Windows breakdown above named `VideoFrame::duplicate` as an 8.3 MB copy per
1080p frame (`duplicate_ms` median 4.30). The pixels already live behind an `Arc`
in `crates/or_runtime/src/lib.rs`, so the copy bought nothing: `FrameLease`
gained `shared_software`, and `duplicate` now shares the buffer and charges the
decode budget zero bytes, because a share allocates no pixels and the lease it
came from keeps the buffer accounted until the last share drops.

| row (600 frames, release, Quality) | before | after |
| --- | --- | --- |
| Windows MP4 | 16.789 s / 35.7 fps | 14.925 s / 40.2 fps |
| Windows WebM | 41.202 s / 14.6 fps | 40.379 s / 14.9 fps |
| Windows FFV1 | 26.545 s / 22.6 fps | 25.984 s / 23.1 fps |
| macOS MP4 | 4.559 s / 131.6 fps | 4.407 s / 136.1 fps |
| macOS FFV1 | 4.548 s / 131.9 fps | 4.684 s / 128.1 fps |
| macOS WebM | 9.107 s / 65.9 fps | 9.526 s / 63.0 fps |

Debian moves the same way but less (it was never copy-bound): FFV1 11.653 →
10.164 s (51.5 → 59.0 fps), MP4 7.371 → 7.115 s (81.4 → 84.3 fps), WebM 17.586 →
17.425 s (34.1 → 34.4 fps), all bytes unchanged.

Output bytes are unchanged on every row. The gain lands where the copy was paid
per frame and nothing else dominated: Windows MP4 +12 %, Windows FFV1 +2 %.
The macOS rows move inside the ±5 % host noise this machine carries, so they are
recorded as unchanged rather than as a gain.

### Windows preview after the asm build

`preview_playback_benchmark`, same project copy, 20 s per pass:

| pass | before (no-asm build) | after (asm build) |
| --- | --- | --- |
| cold-start | 14.61 fps, 300 dropped | 23.28 fps, 125 dropped |
| warm-start | 13.98 fps, 318 dropped | 22.22 fps, 154 dropped |
| warm-middle | 13.72 fps, 323 dropped | 22.02 fps, 159 dropped |
| seek | 340.0 ms | 288.3 ms |
| scrub | 263.5 ms | 230.0 ms |

The whole-project MP4 row with the asm build is `230.058 s / 39.7 fps`
(42 743 494 B), against `640.539 s / 14.3 fps` on the shipped build — 2.78× on
the export a user waits for, from a build flag alone.

Windows still cannot hold 30 fps. Every tick costs 35–45 ms while an export frame
costs 24 ms, so the remaining gap is in the tick path itself (one full preview
render plus audio per tick, no pipelining), not in decoding. That is the next
lever and it is not attempted in this pass.

### The viewer frame: publishing in place

Every preview frame leaves the renderer as RGBA and must reach Flutter as
premultiplied BGRA. That conversion used to allocate a second 8.3 MB buffer and
copy into it, which on the Windows build cost 12.8 ms per 1080p frame — a third
of the whole tick budget. `ViewerTextureAdapter::publish_rgba` now takes the
pixels by value and converts them in place, and rejects a stale generation before
doing the work instead of after.

| measurement | before | after |
| --- | --- | --- |
| Windows `preview_publish` | 12.8 ms mean | 9.3 ms mean |
| macOS `preview_publish` | 1.46 ms mean | 1.16 ms mean |
| Windows preview, cold | 23.1 fps, 41 dropped | 27.5 fps, 20 dropped |
| Windows preview, warm | 23.1 fps, 54 dropped | 27.6 fps, 25 dropped |
| Windows preview, middle | 21.1 fps, 69 dropped | 27.1 fps, 33 dropped |
| Windows seek | 288.3 ms | 278.8 ms |

The isolated cost of the conversion alone (`viewer_publish_rgba_conversion_cost`)
is 5.2 ms on Windows and 1.9 ms on macOS including the caller's clone, so the
remaining in-app 9.3 ms is the per-frame 8.3 MB allocation and its page faults,
not the channel swap. Reusing the presentation buffer end to end is the next
lever; it is not attempted here.

### macOS WebM, same load, back to back

The handover carried a 13.1 → 10.8 fps WebM pair that it marked not comparable
because one arm ran on an idle machine and the other on a loaded one. Two
back-to-back whole-project runs on this host, same binary, same project, 9142
frames: **271.776 s / 33.6 fps** and **275.696 s / 33.2 fps**, both writing
15 642 862 B. That closes the pair: the honest same-load row is 33.2–33.6 fps,
and the spread between two adjacent runs is 1.4 %.

### What was considered and not built

- **Proxy media and a preview cache.** Playback already holds the sequence rate
  on macOS (29.95–29.99 fps, no dropped frames) and Debian (29.70–29.85, 1–3
  dropped) with the original 1080p sources, so a proxy would cost quality and
  disk for a rate both hosts already reach. Windows misses the rate because a
  tick spends 25 ms rendering and 9 ms publishing a frame it then drops; a proxy
  would shrink the first number while the second — which is allocation, not
  pixels — stays. Neither is implemented.
- **Staged chunk caching (Blender-style).** The export path is already ahead of
  the writer on every host except where the encoder is the limit (VP9 at 100 ms
  per frame on Windows), and a 1080p frame at 30 fps costs 8.3 MB, so a
  four-stage cache for a 300 s timeline would need tens of gigabytes to help a
  case the measurements do not show.
- **Hardware decode on macOS/Debian.** Copy-back measured 5–18 % slower on
  2026-11-07; the decode stage is now 1.3–2.1 ms on macOS and 3.8–11.3 ms on
  Debian, against a 6–8 ms encoder. Not revisited.
- **A native Metal/VAAPI adapter.** The stages that are slow are not the ones a
  native adapter would replace: on Windows the cost is FFmpeg's missing SIMD (a
  build flag), on Debian it is the readback wait and the FFV1 encoder, on macOS
  it is the BGRA→NV12 conversion the hardware encoder needs. Recorded instead of
  built.

## 2026-11-10 fifth pass — a software frame is now shared, not copied twice

Every software frame crossed two refcounted allocations on its way out of the
decoder and into the viewer: `FrameLease::from_software` turned the decoder's
`Vec<u8>` into `Arc<[u8]>` with `Arc::from(bytes.into_boxed_slice())`, which
allocates a second buffer and copies the whole picture into it (8.3 MB at
1080p), and the viewer publish path paid the same copy again. On Windows those
copies were the difference between 12.8 and 4.6 ms of publish time and a
third of the decode stage.

`FrameLeaseStorage::Software` now holds `Arc<Vec<u8>>` and `from_software` wraps
the decoder's buffer with `Arc::new` — no second allocation, no copy. The
shared-bytes accessors (`FrameLease::software_bytes_shared`, `VideoFrame::shared_bytes`,
`Nv12Planes::from_shared`) follow the same type, so the NV12 plane path keeps
pointing into the decoder's buffer instead of copying it.

Measured on the real project (release, same binary per host, 600 frames unless
noted, `Quality`, output bytes unchanged everywhere):

| Host / profile | before | after | notes |
| --- | --- | --- | --- |
| Windows MP4 | 16.789 s / 35.7 fps | **13.984 s / 42.9 fps** | `decode` median 25.700 → 20.930 ms |
| Windows WebM | 41.202 s / 14.6 fps | 39.818 s / 15.1 fps | `decode` 23.784 → 9.690 ms |
| Windows FFV1 | 26.545 s / 22.6 fps | 25.629 s / 23.4 fps | `decode` 28.293 → 11.591 ms |
| Windows MP4, whole project | 230.058 s / 39.7 fps | **214.491 s / 42.6 fps** | 9142 frames, 42 743 494 B |
| Windows FFV1, whole project | 422.047 s / 21.7 fps | **402.353 s / 22.7 fps** | 624 700 168 B |
| Debian FFV1 | 11.653 s / 51.5 fps | **9.364 s / 64.1 fps** | |
| Debian WebM | 17.586 s / 34.1 fps | 17.093 s / 35.1 fps | |
| Debian MP4 | 7.371 s / 81.4 fps | 7.110 s / 84.4 fps | |
| macOS FFV1 | 4.548 s / 131.9 fps | 4.759 s / 126.1 fps | within run-to-run spread |
| macOS WebM | 9.107 s / 65.9 fps | 9.363 s / 64.1 fps | within spread |
| macOS MP4 | 4.559 s / 131.6 fps | 4.502 s / 133.3 fps | within spread |
| macOS FFV1, whole project | 78.709 s / 116.1 fps | **71.105 s / 128.6 fps** | 9142 frames, 624 685 110 B |
| macOS WebM, whole project | 304.875 s / 30.0 fps | 302.637 s / 30.2 fps | 15 642 862 B |
| macOS MP4, whole project | 118.498 s / 77.1 fps | 115.714 s / 79.0 fps | 50 953 507 B |
| Debian FFV1, whole project | 168.159 s / 54.4 fps | **137.247 s / 66.6 fps** | 624 700 149 B |
| Debian WebM, whole project | 257.699 s / 35.5 fps | 255.212 s / 35.8 fps | 15 643 344 B |
| Debian MP4, whole project | 107.322 s / 85.2 fps | 103.291 s / 88.5 fps | 55 922 510 B |

Preview/playback, same revision and project (30 fps sequence, 20 s per pass):

| Host | before | after |
| --- | --- | --- |
| macOS | 29.97 / 29.97 / 29.98 fps, publish 1.16 ms, seek 51.7 ms | 29.98 / 29.99 / 29.99 fps, 0 dropped, publish **0.687 ms**, seek **23.8 ms** |
| Debian | 29.84 / 29.85 / 29.70 fps, seek 76.9 ms | 29.85 / 29.85 / 29.80 fps, seek **70.7 ms** |
| Windows | 27.5 / 27.6 / 27.1 fps, 20–33 dropped, publish 9.3 ms, seek 278.8 ms | **29.25 / 29.47 / 29.25 fps**, 6–14 dropped, publish **4.63 ms**, render median 18.0 ms, seek 240.1 ms |

A 30 fps sequence on a Windows laptop now renders and presents within one frame
budget (tick p95 25.7–32.7 ms) with under 2 % of frames dropped, which is the
first Windows preview row in this document that holds the rate.

### Audio continuity against the callback deadline

Playback audio is mixed in blocks by `mix_audio_window_cached` and handed to the
device callback; a block that takes longer to mix than it lasts is a block the
callback fills with silence. `audio_continuity_benchmark` times that mixer over
the whole 304.7 s timeline in 10 ms (480 frame) blocks with the project's own
93 clips, so the measurement does not need an output device — which matters,
because the Debian runner is headless.

| Host | cache prep | mix p50 | mix p99 | mix max | blocks over 10 ms |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | 0.662 s | 1.195 ms | 1.665 ms | 7.971 ms | **0 / 30 471** |
| Debian i5-13500T | 0.283 s | 1.013 ms | 1.137 ms | 5.846 ms | **0 / 30 471** |
| Windows Core 5 120U | 1.019 s | 5.633 ms | 6.564 ms | 18.701 ms | **7 / 30 471** |

All 30 471 blocks in every run carried signal (`sounding_blocks` equals the block
count), so the mixer never produced a silent hole on its own. The Windows mixer
uses 56 % of a 10 ms deadline where the other two use 10–20 %, which leaves the
smallest margin for a render thread competing with the callback — the seven
overruns are the tail of that margin.

### Whole-project summary at the final revision

The handover rows were taken at `868a090a` over **9000** frames; these are at the
current revision (`b8399f9e`) over the project's full **9142** frames (304.7 s),
same project content, same media hashes, release binary, Quality.

| Host | Profile | handover | now | ratio | output bytes (now) |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | MKV (FFV1) | 9.8 fps | **128.6 fps** | 13.1× | 624 685 110 |
| macOS M5 | WebM (VP9) | 13.1 fps¹ | **30.2 fps** | 2.3× | 15 642 862 |
| macOS M5 | MP4 (H.264) | 89.9 fps | **79.0 fps** | 0.88×² | 50 953 507 |
| Debian i5-13500T | MKV (FFV1) | 18.6 fps | **66.6 fps** | 3.6× | 624 700 149 |
| Debian i5-13500T | WebM (VP9) | 17.3 fps | **35.8 fps** | 2.1× | 15 643 344 |
| Debian i5-13500T | MP4 (H.264) | 77.3 fps | **88.5 fps** | 1.14× | 55 922 510 |
| Windows Core 5 120U | MKV (FFV1) | 6.7 fps | **22.7 fps** | 3.4× | 624 700 168 |
| Windows Core 5 120U | MP4 (H.264) | 33.3 fps | **42.6 fps** | 1.28× | 42 743 494 |

¹ The handover pair for macOS WebM was recorded as not comparable (idle before,
loaded after). The fair same-load A/B on this host reads 33.6 and 33.2 fps today,
so the honest ratio for WebM is "at least 2.5× against a loaded-host row".
² macOS MP4 does not move: the handover itself records untraced macOS MP4 rows
between 89.9 and 121.4 fps (a ±35 % spread on this host), and today's host
carries a persistent GUI load. MP4 was already decode-bound at 5–12 ms/frame and
none of the changes targeted that path; the row is reported as unchanged within
host noise, not as a regression.

The FFV1 rows are not byte-comparable with the handover's: the old pipeline threw
the source chroma away through a 4:2:0 round trip, so the old files were larger
(665 299 123 B on macOS) and less accurate. The new files keep the source chroma,
which is why FFV1's speedup and its size change arrive together.

### Decoder sessions survive a seek

`RenderResources::decode_video_frame_for` keyed its decoder LRU by
`(program, generation, source, output)` and dropped every entry whose generation
differed from the current one. The generation changes on **every seek**, so each
scrub step threw away the decoder it had just warmed and the next step opened a
new one — for media that had not changed at all. The generation belongs to the
preview request, not to the media; the program key already retires sessions when
the project actually changes.

Dropping the generation from the key (and from the three decode entry points) is
the whole change. Export was never affected: it already passed `None`.

| Host | Scrub p50 | Scrub p95 | Seeks completed in a 3 s cap | Seek p50 |
| --- | --- | --- | --- | --- |
| macOS, per-generation (A/B arm) | 20.0 / 31.2 ms | 28.1 / 41.2 ms | — | 24.7 / 34.5 ms |
| macOS, shared sessions | **16.0 / 14.2 ms** | 19.3 / 17.4 ms | — | 25.4 / 25.6 ms |
| Windows, per-generation (A/B arm) | 194.3 / 193.1 ms | 242.3 / 265.1 ms | 27 of 60 | 231.5 / 224.1 ms |
| Windows, shared sessions | **116.7 / 112.8 ms** | 172.7 / 170.0 ms | **41–42 of 60** | 219.1 / 222.6 ms |

The A/B arm cleared the cache on every request, which is what the generation
filter did across seeks. Decoder opens in a 20 s macOS preview run fell from 38
to 14. Playback was unchanged (29.91–29.98 fps, 0 dropped) and every export
profile still writes the same bytes (`28 603 524` / `1 001 684` / `2 864 409`).

### Preview at the final revision

12 s per pass, 60 Hz tick loop, release binary, same project content per host.

| Host | cold / warm / middle fps | dropped | tick p95 | seek p50 | scrub p50 | publish p50 |
| --- | --- | --- | --- | --- | --- | --- |
| macOS M5 | 29.98 / 29.91 / 29.96 | 0 / 0 / 0 | 5.5 / 10.4 / 10.2 ms | 29.3 ms | 14.1 ms | 0.68 ms |
| Debian i5-13500T | 29.82 / 29.95 / 29.91 | 0 / 0 / 1 | 22.0 / 21.5 / 19.8 ms | 78.2 ms | 31.7 ms | 1.52 ms |
| Windows Core 5 120U | 29.17 / 29.63 / 29.16 | 0 / 0 / 9 | 32.4 / 32.9 / 25.4 ms | 234.2 ms | 121.0 ms | 4.64 ms |

Windows still lands just under the 30 fps line because its render call takes
18.1 ms at the median (`preview_render` p99 182 ms when a seek lands on a cold
source), and its publish is 4.6 ms against macOS's 0.68 ms. Both are memory work:
a 1080p frame is 8.3 MB and the Windows host moves it more slowly. The scrub
column is the one this pass changed: it was 51.5 ms on macOS, 76.2 ms on Debian
and 194.3 ms on Windows before decoder sessions survived a seek.

## 2026-11-11 — the writer thread was the WebM serializer

Last reviewed: 2026-11-11

Revision `51d4a17f` on top of `6efd218c`. The workload is the owner's real
project (`13.orproj`, 9 142 frames, 1920×1080, Quality) with its media; the
600-frame rows are the same project truncated with `OR_PROJECT_BENCH_FRAMES`.

### What the trace showed

`OR_ENCODER_TRACE=1` splits `write_video_frame` into the preparation half
(`frame::Video::new`, the row repack and the swscale pass) and the encoder half
(`send_frame` plus `drain_video_packets`). On macOS at 600 frames:

```
OR_ENCODER_TRACE frames=600 prep_ms_per_frame=11.399 send_ms_per_frame=11.565
                 alloc=0.001 copy=0.322 scale=11.076
```

Preparation is half of the writer thread and 99 % of it is the swscale pass.
The row copy is 0.32 ms and allocation is nil, so the cost is the colour
conversion itself, not the buffer movement around it. Those split numbers carry
the host load of the moment; the standalone probe below was re-taken on the idle
machine, where one RGBA→YUV420P 1080p conversion costs 4.63 ms/frame through the
pinned libraries against 1.63 ms/frame for an asm-enabled FFmpeg (8.741 ms and
3.07 ms on the loaded host — the ratio is what repeats).

`ps` summed over the process during a real WebM export gave 347–382 % of ten
logical cores: about six cores idle while one thread alternated between
converting and encoding.

Two facts shaped the fix:

- `scaling::Context` owns a raw `*mut SwsContext` and is not `Send`, so a scaler
  cannot be handed to another thread. The worker has to build its own.
- FFmpeg's `threads` AVOption for libswscale defaults to 1 and `sws_getContext`
  never changes it. Enabling it needs the slice API (`sws_receive_slice`), not
  `sws_scale`, and a CLI probe of `scale=threads=8` bought only 15 % while burning
  more CPU. Intra-frame parallelism was the wrong axis.

### The change

`write_video_frame_owned` takes ownership of the rendered buffer and hands it to
a preparation thread that owns its own scaling context; the writer thread then
encodes the oldest prepared frame. Depth is one frame and results are taken in
submission order, so frame order and the bitstream are unchanged. FFV1 has no
scaler and keeps the inline path. `OR_EXPORT_PREP=inline` forces the serial
writer back on for paired runs on one binary.

`crates/or_media/src/encoder.rs` (`write_video_frame_owned`, `PackedVideoPrep`,
`repack_packed_frame`) and `crates/or_app_bridge/src/preview.rs` (the writer loop
hands the buffer over).

### 600 frames, three interleaved runs per arm on one binary

The macOS host was idle for these rows (load average 2.4). An earlier set of
runs on the same code was taken while the machine carried other work and read
19 % instead of 36 %; load is not a detail on a fanless laptop, so the idle rows
below replace them.

| Host | Profile | Inline | Pipeline | Change |
|---|---|---:|---:|---:|
| macOS M5 | webm | 72.8 / 72.3 / 70.6 fps | **100.5 / 96.9 / 95.0 fps** | +36 % |
| macOS M5 | mkv | 84.9 / 84.0 / 81.3 fps | 84.2 / 81.6 / 82.7 fps | — |
| macOS M5 | mp4 | 88.7 fps | 92.9 fps | noise |
| Debian i5-13500T | webm | 35.9 fps | **53.0 fps** | +47 % |
| Debian i5-13500T | mkv | 64.5 fps | 63.9 fps | — |
| Debian i5-13500T | mp4 | 85.4 fps | 85.3 fps | — |
| Windows Core 5 120U | webm | 21.2 fps | **28.1 fps** | +33 % |
| Windows Core 5 120U | mkv | 41.5 fps | 41.5 fps | — |
| Windows Core 5 120U | mp4 | 64.5 fps | 65.9 fps | noise |

Output bytes are identical on every row (webm 1 046 196, mkv 28 603 524, mp4
2 866 159 macOS / 3 389 778 Debian / 2 602 736 Windows), and the decoded video
and audio of all three profiles are bit-identical between the two paths:

| Profile | Decoded video | Decoded audio |
|---|---|---|
| webm | `83388b57edda197bda0d8b6cbf33168f` | `3e09566a45c4b950943f4281ba677109` |
| mkv | `bd1386bf9bbf65eedd07f2ee93f74cff` | `e24213d280c1f7e44e51df5735347175` |
| mp4 | `5ec58d5bf89d52d2eb9cdad0d99b46c5` | `f4b6875752965bacc88f73ea4581fffe` |

### Whole project, 9 142 frames

Only WebM can change: FFV1 has no scaler and the MP4 profile takes the NV12
path, so both keep the inline writer. Paired runs on one binary, macOS idle
(load average 2.4–3.5):

| Host | Profile | Inline | Pipeline | Bytes |
|---|---|---:|---:|---:|
| macOS M5 | webm | 73.3 / 61.7 fps | **83.6 / 79.7 fps** | 16 315 944 |
| Debian i5-13500T | webm | 37.0 fps | **54.0 fps** | 16 316 418 |
| Windows Core 5 120U | webm | 32.0 / 20.7 fps | **30.8 / 30.8 fps** | 16 316 417 |

Single-arm whole-project rows at this revision, for reference: macOS mp4
171.0 / 175.9 fps (50 988 432 / 50 988 455 B) and mkv 155.4 / 152.0
(624 685 110 B); Debian mp4 93.6 / 90.0 (55 958 519 B) and mkv 66.6 / 66.5
(624 700 149 B); Windows mp4 86.9 / 86.3 (42 777 751 B) and mkv 44.1 / 43.9
(624 700 168 B).

The macOS whole-project rows were taken on a machine whose load average moved
between 2.4 and 7.7 during the series, and the same binary gave mp4 anywhere from
94 to 176 fps depending on that load. Read a macOS whole-project number only next
to its pair. The Windows inline arm lost a third of its throughput on the second
rep while the pipelined arm held 30.8 both times, which is the stability the
extra thread buys when the host is also running an antivirus scan.

### What is left on WebM

Measured again on the idle host, because the first set of ceiling numbers was
taken while the machine was busy and overstated the ceiling by more than 2x:

| | 600 frames | fps |
|---|---:|---:|
| libvpx-vp9 CLI, 10 threads, on the rendered content | 5.167 s | 116 |
| libvpx-vp9 CLI, 12 threads, same source | 5.194 s | 115 |
| app, pipelined writer | 5.857 s | 102 |

So the app now reaches 88 % of what libvpx alone can do on this content, and the
remaining writer-thread time is libvpx itself: at the new revision the traced
`encode` stage is 8.06 ms/frame median while the conversion has moved off the
thread.

The one remaining conversion cost is the `--disable-asm` build. Measured on the
idle host: one RGBA→YUV420P 1080p conversion costs 4.63 ms/frame through the
pinned libraries and 1.63 ms/frame through an asm-enabled FFmpeg — 2.8x, the same
ratio the loaded run showed. That is a packaging change, not a code change, and
it is the one item here that a user does not get until the external FFmpeg lane
stops passing `--disable-asm`
(`.github/workflows/platform-verification.yml:23-40`). The local Windows build
used for these Windows rows already has asm enabled; the shipped Windows DLLs do
not. Note that the asm reference is a different FFmpeg version (9.0.1 against the
pinned 8.1.3), so the ratio is the claim, not the absolute value.

### Preview and audio at this revision

| Host | Preview fps (cold/warm/middle) | dropped | seek p50 | scrub p50 | Audio mix mean / max | Overruns |
|---|---|---|---:|---:|---|---:|
| macOS M5 | 29.85 / 29.95 / 29.95 | 2 / 0 / 0 | 28.2 ms | 16.6 ms | 0.005 / 0.081 ms | 0 of 30 471 |
| Debian i5-13500T | 29.87 / 29.98 / 29.90 | 2 / 0 / 2 | 60.5 ms | 28.8 ms | 0.007 / 0.079 ms | 0 of 30 471 |
| Windows Core 5 120U | 29.44 / 29.88 / 29.90 | 2 / 2 / 2 | 129.1 ms | 73.4 ms | 0.020 / 5.863 ms | 0 of 30 471 |

The audio numbers are the effect of `72fbeae1`: the mixer used to scan all 93
clips and every cached chunk on every 10 ms block, which cost 5.63 ms of a 10 ms
deadline on Windows and overran it 7 times in 30 471 blocks. The cached chunks
now carry an end time and the mixer jumps to the first chunk that can still
overlap the block, so the same mix runs in 0.021 ms and never overruns, including
while a preview plays and seeks at the same time.

### Rejected at 2026-11-11, with the numbers

Each item was implemented far enough to measure, then dropped. They are recorded so
the next pass does not re-derive them; the conditions that would reopen one are
named. The contract each belongs to is in
[specs/components/decoder/spec.md](../specs/components/decoder/spec.md),
[specs/components/encoder/spec.md](../specs/components/encoder/spec.md) and
[specs/features/preview-playback/spec.md](../specs/features/preview-playback/spec.md).

| Experiment | Measured | Why it was dropped | Reopens if |
|---|---|---|---|
| u32-masked RGBA→BGRA swap in `publish_rgba` | Windows 6.369 ms vs 4.665 baseline | Publish is memory-bound; the mask work costs more than it saves | The copy stops being the bottleneck |
| Scan once for opaque pixels + branchless swap | 6.483 ms Windows, 1.687 ms macOS | Worse than baseline on both hosts | — |
| Single contiguous readback copy | `rb_repack` 3.812 vs 3.806 ms | Page faults dominate, not the number of copies | The readback is re-laid-out to touch fewer pages |
| Decoder packet prefetch (`in_flight` queue) | Windows MP4 43.0→44.3 fps, unchanged elsewhere | The gain did not survive contention with other work | Decode is isolated from the rest of the export |
| Slice-threaded decode | macOS 123.9 vs 146.9 fps, Windows 35.5 vs 43.6 | Slower on both hosts | A codec path that actually parallelises slices |
| VP9 `tile-columns` 3/4 with `threads` 8 | Windows 15.3–16.3 fps, identical bytes | Below the current row; the encoder is not tile-limited | A wider CPU, or a different libvpx build |
| FFV1 slices 4/8/16 | s16 +3.4 % but 28 603 524 → 28 151 141 B | The layout change is not free for downstream tools | A consumer that needs that slice layout anyway |
| `h264_mf` with `hw_encoding=1` | 22 668 163 B vs 2 602 736 B; CLI wrote 0 bytes | The reachable Media Foundation MFT is the software one | A machine with a real hardware MFT |
| Exact-target fast path in `frame_at` | Windows seek p50 249.0 vs 260.2 ms, scrub 118.5 vs 119.1 | Inside the run-to-run spread; `av_seek_frame` lands before the target anyway | A codec whose seeks land far from the target |
| `OR_DECODE_THREADS` sweep 2/4/6/auto | seek 358.5/232.1/202.7/249–260 ms, scrub 279.4/143.5/122.4/118.5 | `auto` wins scrub, and the 6-thread row is 7 samples | A larger sample on a part with different core counts |
| Instruments Time Profiler on the export bench | Only harness and poll-loop stacks | Attaching it to the bench names nothing; `sample` gave the real thread inventory | — |

Not repeated per the 2026-11-11 brief, because earlier receipts already cover them:
hardware decode with CPU copy-back, queue-depth increases, the reverted RGBA
readback queue, the reverted publish-lock change, release-only row copy,
proxy/staged caches, and native Metal/VAAPI adapters.

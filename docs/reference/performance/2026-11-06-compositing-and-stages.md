# Compositing, conversion and stage occupancy (2026-11-06)

Last reviewed: 2026-11-12

Scope: the first measured campaign: GPU text compositing, the stage correction that followed it, the copy-free plane handoff, the ink-rectangle scissor, hardware decode measured and not adopted, and per-stage occupancy on all three hosts.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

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

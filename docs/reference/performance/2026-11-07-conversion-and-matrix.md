# Conversion, readback and the format matrix (2026-11-07)

Last reviewed: 2026-11-12

Scope: the keyframe baseline, one-pass NV12 conversion, the queued NV12 readback and its cost, and one matrix of formats, profiles and stages taken at a single revision.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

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

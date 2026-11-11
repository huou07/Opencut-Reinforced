# Stage traces, per-profile encoders and the 4K split (2026-11-08 to 2026-11-09)

Last reviewed: 2026-11-12

Scope: the per-stage trace that named the slow stage, the readback experiments it rejected, the encoder work that shipped, every profile's encoder ceiling, the 4K stage split, and the three-host rows at one revision that closed the two open questions.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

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

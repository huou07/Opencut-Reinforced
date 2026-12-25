# Export and render performance

Last reviewed: 2026-12-22

Scope: how export and render throughput is measured on a real host, the hosts it
is measured on, what the rows prove, the current ceilings, and the index of the
campaign pages that carry the dated numbers. Workload definitions and the
profile contract live in [export](../features/export.md); the contract each
number is held against is in
[specs/features/export/spec.md](../specs/features/export/spec.md).

Every row in this family was produced by the harnesses and the product build
described below. A page holds one measurement campaign whole, because most rows
interleave the three profiles in one session and a profile split would separate
arms that were taken back to back.

## Current ceilings

The numbers a new row is read against, at the revision named in each campaign
page. Whole project, the owner's 9 142-frame project at 1920x1080 Quality:

| Host | MKV (FFV1) | WebM (VP9) | MP4 (H.264) |
|---|---:|---:|---:|
| macOS M5 | 164.0-223.2 fps | 94.5-125.7 fps | 266.4-267.6 fps |
| Debian i5-13500T | 67.2-67.5 fps | 54.3-54.7 fps | 181.7-188.4 fps |
| Windows Core 5 120U | 41.6-42.5 fps | 24.6-31.2 fps | 40.5-85.9 fps |

All three rows are post-[SIMD build](performance/2026-11-12-simd-build.md),
and on each host an `arch=c` control prefix rebuilt from the same recipe
reproduced the older figure (macOS 170.2 fps against a 171-176 ceiling, Debian
93.2 against a 93.6-90.0 ceiling, Windows 40.5 against a 43.9 ceiling), so the
before and after on every host are the same measurement. The Debian ranges are
three runs each taken at a load average below one; the same rows taken with two
exports running at once are wrong by up to 20 % and are not used. The macOS MP4
row is three consecutive runs (267.3 / 267.0 / 266.5 fps) at a load average of
1.5-2.5, and it is stable to 0.3 %; the macOS WebM and FFV1 rows are the same
three-run shape but their host load rose from 2.6 to 9.7 during the sequence, so
their ranges are the honest dispersion rather than a steady-state figure — the
first run of each (117.5 WebM, 164.8 FFV1) is the one taken with the host at
rest. The Debian WebM
and MP4-short-range comparison is also on that page: WebM came out 0.98x, within
noise of parity.

The Windows range is wide because the two rows are far apart but the runs inside
each are not: SIMD gave 85.9 fps for MP4 forward and 86.9/72.5 fps interleaved,
the asm-less prefix gave 40.5 forward and 33.8/33.3 interleaved. A thin Core 5
120U drifts under sustained load, so the honest Windows figure is the interleaved
one: **2.2-2.6x for MP4, 1.27x for WebM, unchanged for FFV1**. The encode-only
rows interleaved five times each are the tight measurement and show the mechanism
without render or thermal noise: WebM 30.4-31.8 (`arch=c`, median 30.6) against
56.5-57.6 (SIMD, median 57.4), i.e. **1.88x**, with MP4 (median 273.4 against
277.9, within noise) and FFV1 (66.3 against 66.0) unchanged — exactly the split a
conversion-only win predicts. Windows rows come from the interactive desktop
session through `schtasks /IT`; the same rows over SSH read about 25 % low, which
is the session-0 demotion documented on the Windows profiling page.

Preview at the same revision holds 30 fps on every host; the difference between
hosts is in the tail, not the rate. Seek p50 is 27.1 ms on macOS, 64.5-75.1 ms on
Debian and 155.8 ms on Windows; scrub p50 is 11.3 / 26.6-30.5 / 75.1 ms. The
Debian preview row is read with one caveat the bench prints itself: that host has
no audio output device, so every tick of the playback loop records
`could not inspect audio output device`, and the frame rate and seek figures come
from a run whose audio path never opened. The Debian preview numbers are
therefore video-path evidence, not an A/V claim. The Windows
row was re-taken with a SIMD prefix and improved on scrub
(73.4 -> 75.1 p50, 129.1 p99) while seek stayed flat, which matches the mechanism:
a seek pays decoder open plus cold decode, and opening a container is not a
conversion. The Windows `cold-start` pass also shows a 171 ms mean drift that the
warm passes do not (11.8 / 12.3 ms), because the first pass spends its opening
frames filling the audio device buffer; it settles rather than growing, so it is a
startup transient, not A/V drift.

Windows audio against the callback deadline at the same revision: 30 471 blocks,
mix mean 0.022 ms, p99 0.039 ms, max 0.917 ms against a 10 ms deadline, zero
overruns, every block sounding — the same shape as macOS (0.006 ms) and Debian
(0.008 ms, p99 0.016, max 0.135, also zero overruns and every block sounding) with
a wider tail, as expected on a 15 W part. Debian's number is measured on the
mixer, not through a device: that host has no audio output, so the loop is timed
directly rather than from a callback.

Audio continuity under a concurrent full export (macOS, the 9 142-frame WebM row
running in the background while the audio loop is timed): 30 471 blocks, mean
0.006 ms, p99 0.014 ms, max 0.684 ms against the same 10 ms deadline, **zero
overruns**, every block sounding. The mixer's max rises from 0.083 ms alone to
0.684 ms with an export saturating the machine while the mean does not move,
which is the intended behaviour: the work per block is unchanged and the tail
absorbs the scheduling jitter.

## Where the campaigns are

| Campaign | What it settled | Filepath |
|---|---|---|
| Compositing, conversion and stages (2026-11-06) | GPU text compositing replaced the per-frame RGBA path; the text penalty was a stage-comparison artefact; copy-free plane handoff, the ink scissor, hardware decode refused, and per-stage occupancy | [performance/2026-11-06-compositing-and-stages.md](performance/2026-11-06-compositing-and-stages.md) |
| Conversion, readback and the format matrix (2026-11-07) | Keyframe baseline, one-pass NV12 conversion, queued NV12 readback and what the queue costs, and one revision measured across formats, profiles and stages | [performance/2026-11-07-conversion-and-matrix.md](performance/2026-11-07-conversion-and-matrix.md) |
| Stage traces, per-profile encoders and the 4K split (2026-11-08 to 2026-11-09) | The per-stage trace that named the waiting stage, the readback experiments it rejected, every profile's encoder ceiling, the 4K stage split, and three hosts at one revision closing the two open questions | [performance/2026-11-08-stage-trace-and-profiles.md](performance/2026-11-08-stage-trace-and-profiles.md) |
| The owner's project across three hosts (2026-11-10) | Where each format is bounded on real footage, the copy and core accounting, and the render-call breakdown that stopped copying an RGB frame into planes | [performance/2026-11-10-owner-project.md](performance/2026-11-10-owner-project.md) |
| Preview, decode and audio rows (2026-11-10) | The preview measurements this reference was missing, the Windows build that was 10x slow, sharing the decoded frame, in-place viewer publish, and audio against the callback deadline | [performance/2026-11-10-preview-and-audio.md](performance/2026-11-10-preview-and-audio.md) |
| The writer thread was the WebM serializer (2026-11-11) | Splitting the writer into preparation and encode, the next-frame preparation worker, paired 600-frame and whole-project runs, and what is left on WebM | [performance/2026-11-11-webm-writer.md](performance/2026-11-11-webm-writer.md) |
| The packaged FFmpeg had every SIMD path compiled out (2026-11-12) | What `--disable-asm` really does (`arch=c`, no NEON), the same-version same-binary A/B across writer and decoder rows, and the recipe plus verifier change that shipped it | [performance/2026-11-12-simd-build.md](performance/2026-11-12-simd-build.md) |
| Rejected experiments, with the numbers | Every path already paid for, the measurement that dropped it, and the condition that would reopen it | [performance/rejected-experiments.md](performance/rejected-experiments.md) |

## Measuring method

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

## Spatial effect cost

The export rows above pay the CPU effects once per affected frame before the
layer reaches the compositor, so their cost is invisible in an encode-bound row.
Measured on the local M5 through
`crates/or_render/tests/compose_stage_cost.rs::visual_effect_stage_cost`, one
1080p RGBA frame whose source is a real rasterised title:

| row | ms | note |
|---|---:|---|
| copy | 0.405 | the floor: a full pass with no effect |
| brightness | 3.064 | |
| contrast | 3.473 | |
| saturation | 3.785 | |
| blur 8 px | 27.560 | 50.154 before the sliding-window rewrite |
| blur 64 px | 27.962 | flat: the pass count is radius-independent |
| blur 128 px | 28.294 | the stored maximum |
| all four | 36.701 | 59.123 before the rewrite |

Reading: a blur is ~70x a colour grade and is the only effect that needs a budget
of its own; the colour effects sit inside a frame's decode cost. The blur's
radius-invariance is a property of the formulation (two separable passes at any
radius), not a measurement artefact, and it is why the row does not need a ladder.
These are macOS rows; Debian and Windows stage rows are unmeasured, so no
cross-host claim is made.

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

## Debian Linux campaign, 2026-12-22

Host: Debian, 13-debian real project (5 tracks, 94 media, 194 captions,
9342 frames at 1080p30, FFV1 BGRA source), `export_project_benchmark` 300-frame
window; FFmpeg 8.1.3 prefix `/home/huou07/or-build/ffmpeg-8.1.3-install`; warm
cache. The host has Intel UHD 770 VA-API; the linked build probes cleanly (64×64
NV12 h264_vaapi works, `vainfo` lists VAEntrypointVLD/EncSlice and the Intel iHD
driver). MP4 uses `h264_vaapi` low-power; WebM uses libvpx VP9; MKV uses FFV1.
`OR_EXPORT_TRACE=1` named the bottlenecks: MP4 render-thread-bound (render median
5.0 ms, of which decode median 4.4 ms — swscale BGRA→NV12 — while encode median
2.7 ms was hidden); WebM encoder-bound (encode median 17.5–20.9 ms, render
6.8 ms); MKV encoder-bound (encode median 7.4–10.3 ms, render 6.8 ms).

| Arm (300 frames, same project/content/quality) | MP4 (VA-API) | WebM (VP9) | MKV (FFV1) |
|---|---:|---:|---:|
| decoder direct packed-RGB fast path OFF (swscale; 16-thread FFV1 new cap) | 150.1 fps / 1.998 s / 1 713 661 B | 47.6 fps / 6.307 s / 623 732 B | 108.3 fps / 2.771 s / 16 276 849 B |
| fast path ON (direct packed RGB + direct same-size NV12; reusable scaler output) | 168.9 fps / 1.776 s / 1 719 980 B | 46.8 fps / 6.410 s / 623 732 B | 108.4 fps / 2.769 s / 16 276 849 B |
| peak RSS (VmHWM, 16-thread FFV1, fast ON) | 601 MB | 951 MB | 793 MB |

For WebM and MKV the fast path produced **byte-identical files** (623 732 and
16 276 849 bytes) and the throughput is encoder-bound, so the decode saving is
hidden (render median moved but wall time did not). For MP4 the direct NV12
converter moved decode median 4.4–4.5 → 3.3–3.4 ms (RGBA decode 4.4–4.5 → 2.4 ms)
and export 150.1 → 168.9 fps (+12.5 %); the H.264 file size moved by 0.37 % and
the decoded picture is closer to the source than swscale's (reconstruction PSNR
51.09 vs 51.01 dB, luma byte-identical, chroma max 6 counts on 290 of ~1.04 M
samples above 1; decoder spec R15). The direct converter is a 0.83 ms C reference
/ ~1.5 ms safe-Rust loop replacing a 2.8 ms swscale pass. RGBA decode + GPU
NV12 conversion was rejected: decode 4.4 → 2.4 ms but compose 0.6 → 1.6 ms,
encode 2.7 → 3.7 ms and 124–128 fps against 146, with a 1–2 % byte change from
the different colour round trip. FFV1 16 threads was adopted (104.6–108.4 vs
98.6–98.7 fps at 8, identical 16 276 849 bytes; 20 threads gave no further gain
on the sweep); VP9 4/8/16-thread sweep was 48.0–48.7 / 44.9 / 48.0–48.7 fps with
identical bytes, so the 16 clamp stays. VA-API hardware decode was not adopted:
FFV1 has no VA-API decoder, and software H.264/VP9 decode plus copy is already
faster than the measured hardware copy-back path; QSV is absent from the linked
FFmpeg build. Hardware encode therefore stays h264_vaapi, which is already the
MP4 path and was hidden behind the render thread in this workload.

AI generation benchmark, real 30 s 154-node `nuclear-plant` MotionScene through
`materialises_at_project_generation_settings_for_benchmark` (FFV1 Matroska,
FFmpeg linked, same host):

| Target | Frames written | Wall | fps | Bytes | `ffprobe` |
|---|---:|---:|---:|---:|---|
| 1920×1080 @ 30/1 | 900 | 11.183 s | 80.5 | 58 492 230 | 1920×1080, 30/1, 900 frames, 30.000 s |
| 1920×1080 @ 60/1 | 1800 | 25.478 s | 70.7 | 116 932 186 | 1920×1080, 60/1, 1800 frames, 30.000 s |
| 1280×720 @ 30/1 | 900 | 6.655 s | 135.2 | 38 240 317 | 1280×720, 30/1, 900 frames, 30.000 s |

Frame hashes of the first 20/40 frames show every even 60 fps frame pixel-identical
to the corresponding 30 fps frame and odd 60 fps frames distinct, confirming
30 fps is rendered at 30 exact instants (not a 60 fps loop thinned to half) and
60 fps is a real re-render at twice the instants with the same duration. The
30→60 cost is 1800 frames / 25.478 s = 70.7 fps against 80.5 fps at 30 (the
larger canvas/frame writer dominates, not a 2× frame loop); 720p30 is 135.2 fps.

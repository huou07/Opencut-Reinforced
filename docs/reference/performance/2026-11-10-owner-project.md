# The owner's project across three hosts (2026-11-10)

Last reviewed: 2026-11-12

Scope: the first three passes over the owner's real 9 142-frame project: where each format is bounded, the copy and core accounting, and the render-call breakdown that removed a per-frame plane copy.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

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

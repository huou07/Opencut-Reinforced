# Rejected experiments, with the numbers

Last reviewed: 2026-11-12

Scope: every experiment that was implemented far enough to measure and then
dropped, the measurement that dropped it, and the condition that would reopen
it. Nothing here is a limit of the product; each is a path already paid for.

The contract each item belongs to is in
[specs/components/decoder/spec.md](../../specs/components/decoder/spec.md),
[specs/components/encoder/spec.md](../../specs/components/encoder/spec.md) and
[specs/features/preview-playback/spec.md](../../specs/features/preview-playback/spec.md).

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

## Smaller decisions recorded in the campaign pages

These were measured in the campaigns and dropped there; they are listed here so
one page answers "has this already been tried":

- Hardware decode with VideoToolbox hwaccel — measured and not adopted,
  [2026-11-06 campaign](2026-11-06-compositing-and-stages.md#hardware-decode-measured-and-not-adopted-2026-11-06).
- The readback experiments of 2026-11-07 and the decode-thread sweep —
  [2026-11-08 campaign](2026-11-08-stage-trace-and-profiles.md#readback-experiments-measured-and-rejected).
- The paths considered and not built in the 2026-11-10 third pass —
  [2026-11-10 preview campaign](2026-11-10-preview-and-audio.md#what-was-considered-and-not-built).

## Measured dead ends (2026-10-27)

Five candidates were measured on the same host and refused; recording them stops
the next attempt from repeating the work:

- **Assembly.** A local FFmpeg 8.1.3 built without `--disable-asm` decoded the
  same 1080p H.264 clip at 310.9 fps against 308.8 fps for the shipped
  `--disable-asm` build, and `yuv420p`→BGRA conversion came out within noise of a
  NEON build. The cost of that conversion is memory traffic, not missing SIMD, so
  the flag buys nothing at this size. **Superseded in part on 2026-11-11:** this
  holds for decode and for `yuv420p`→BGRA, but not for the RGBA→YUV420P pass on
  the WebM/MP4 writer. Measured idle, the shipped build converts a 1080p frame
  in 4.63 ms against 1.63 ms for an asm-enabled build (11.08 ms against 3.07 ms
  on a loaded host) — the same 2.8× on the single hottest stage. See
  [2026-11-11-webm-writer.md](2026-11-11-webm-writer.md), "What is left on WebM".
  **Closed on 2026-11-12:** the flag was removed from every recipe, and a
  same-version same-binary A/B on macOS arm64 priced it at 1.59× on the WebM
  writer's encode row and 2.28× on decode-to-RGBA. The 2026-10-27 numbers above
  were taken on a different host with FFmpeg 9.0.1, which is why they disagreed.
  See
  [2026-11-12-simd-build.md](2026-11-12-simd-build.md). Do not re-open this with
  a probe that only measures decode-to-BGRA or YUV→RGB; those were never the
  affected direction.
- **Assembly on Windows (2026-11-07).** A local FFmpeg 8.1.3 for MSVC with
  `--disable-asm` removed decoded the same 1080p H.264 clip to NV12 at 218.8,
  221.7 and 220.2 fps against 211.7 and 213.3 fps for the shipped
  `--disable-asm` DLLs on the Windows host (Intel Core 5 120U, 12 threads, 300
  frames). That ~4% is inside the gap to the Debian host (768.6 fps NV12, 20
  CPUs), which the host's 14-core i5-13500T explains, not the flag: Debian's
  packaged build shipped `--disable-asm` at that time too and still decoded at
  768.6. The
  ad-hoc build also aborted the full export path with `0xC0000005`, so it was not
  adopted; the shipped flag stays. **Superseded on 2026-11-12:** the flag was
  removed from the shared recipe, and the pinned lane (not that ad-hoc MSVC
  build) runs the whole export suite clean on macOS and Debian. The
  `0xC0000005` crash is still unexplained and must be re-checked on the Windows
  host before that host's rows are quoted as asm evidence; the 4 % NV12 figure
  above was already inside host noise and is not the claim.
- **VideoToolbox decode.** Software 1080p H.264 decode already runs at 309 fps
  and spends 0.97 CPU-seconds on ten seconds of video — about a tenth of one
  core. VideoToolbox would remove most of that tenth, and the vendored build does
  not ship a hardware decoder; the plumbing needs raw `AVCodecContext` handling
  outside the safe binding. Not worth it at 1080p; revisit at 4K or HEVC.
- **Encoder thread count.** VP9 exports at 0, 4, 8 and 10 explicit threads land
  within 3.44–3.56 s of each other on the same 90-frame workload, because
  libvpx's own threading already scales through the frame budget. Setting a
  thread count changed nothing worth keeping.
- **Higher VP9 quality.** `deadline=good, cpu-used=4, crf=32` raises SSIM from
  0.9778 to 0.9811 on a 1080p clip but costs 4.6× the encode time (355 → 76.5
  frames/s) and about 10% of end-to-end wall time. The delivery defaults stay as
  they are until an export-quality decision asks for that trade.

What is left for the GPU is MotionScene rasterisation, which is still a CPU
rasteriser, and zero-copy surfaces between the renderer and the encoder. Both are
their own increments with their own evidence.

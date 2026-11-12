# Linux — profiling

Last reviewed: 2026-11-11

Scope: how to measure on the Debian host, how to attribute cost to CPU or GPU, the
measured stage ladder, and which conclusions this host cannot support. Rows and
commands live in
[reference/export-performance.md](../../../reference/export-performance.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export performance — measured rows and the benchmark command | You need a row or a cross-host comparison | `docs/reference/export-performance.md` |
| Media capability matrix — measured import/decode/encode rows | You need a codec claim for this host | `docs/reference/media-capability-matrix.md` |
| Hardware profiles — detected GPU, opened encoders, chosen plan | You are explaining a fallback on this host | `docs/reference/hardware-profiles.md` |

## Method

- **Run inside a real compositor.** Headless Weston on the UHD 770 for anything that
  claims GPU work; `xvfb-run` with `LIBGL_ALWAYS_SOFTWARE=1` is software and must be
  labelled as such.
- **Attribute before optimizing.** Export stages come from the writer's per-frame
  timings; whole-process cost comes from `perf stat` (5.86 CPUs of 20 used, IPC 4.40
  on P-cores and 3.68 on E-cores, 62.4 % cache-miss rate on the FFV1 workload).
- **GPU engine counters decide whether the GPU is the bottleneck.** On an FFV1
  export the single render engine is 89.9 % busy while the video engine is at 0 %:
  compositing saturates this GPU class, encoding does not.

## Stage ladder at `d2338eba` (600 frames, 1080p Quality)

| Profile | fps | Dominant stages (median) |
|---|---|---|
| MP4 | 85.9 | `decode` 10.03 (software H.264 in the then-shipped `--disable-asm` prefix) → `wait` 5.88 → `encode` 2.23 (VAAPI) |
| MKV | 63.3 | `render` 15.69 (`compose` 13.37), `encode` 10.75, `wait` 4.70 |
| WebM | 51.3 | `encode` 16.94 (p95 22.54), `render` 16.17 (`compose` 13.77) |

Preview holds the rate (29.87/29.98/29.90 fps) with a wider tail than macOS: tick
p95 16.6–21.4 ms, seek p50 60.5 ms, scrub p50 28.8 ms, the top stage being GPU
compositing followed by `decoder_frame`.

## What this host cannot establish

- **Real-device audio is UNVERIFIED.** There is no audio output device; every tick
  logs `could not inspect audio output device` (`errors=1200` across a run). Mixer
  block costs measured here come from a null sink and prove the CPU cost, not device
  continuity.
- **The Flatpak sandbox is BLOCKED, not unverified.** `bwrap` cannot create the
  required namespaces in this environment (`CapEff: 0`); see
  [reference/quality.md](../../../reference/quality.md).
- **NVIDIA and AMD are UNVERIFIED.** Only Intel VAAPI and software paths have
  measurements; do not generalise an Intel row to other vendors.
- The stage ladder above was taken in a `--disable-asm` prefix, which FFmpeg
  configure turns into `arch=c` (no SSE/AVX at all). The recipes stopped passing
  it on 2026-11-12, so a `decode`-heavy row from that table is a property of the
  old build, not of the codec. The canonical `~/or-build/ffmpeg-8.1.3-install`
  prefix on this host was rebuilt from the fixed recipe the same day
  (`ARCH_X86_64 1`, `HAVE_SSE2 1`, `HAVE_AVX2 1`, `HAVE_X86ASM 1`), and its
  whole-project MP4 row moved from 93.2 to 188.1 fps
  ([2026-11-12-simd-build.md](../../../reference/performance/2026-11-12-simd-build.md)).
  The ladder's stage shares have therefore shifted; treat the table as the
  pre-change shape, not as a description of the current build.

## Known limits

- The native UI lane lock `/tmp/aeh-native-ui-<uid>.lock` can be held by an orphaned
  child of a killed lane. Identify it with `fuser` and wait; deleting the lock
  corrupts concurrent runs.
- The i5-13500T is a 2P+8E part: thread-count sweeps move non-linearly (libvpx VP9
  went 19 745 ms at 1 thread to 10 140 ms at 12 threads, 1.95×), so a thread count is
  not a portable tuning.

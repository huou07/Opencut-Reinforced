# macOS — profiling

Last reviewed: 2026-11-11

Scope: how to measure preview and export on macOS, the host conditions that
invalidate a number, the measured stage ladder, and what the ceiling on this class
of machine is. Rows and their commands live in
[reference/export-performance.md](../../../reference/export-performance.md);
platform context is in [platforms/macos/README.md](../README.md).

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export performance — every measured row and the command that produced it | You need a row, a comparison or the exact benchmark command | `docs/reference/export-performance.md` |
| Compose stage cost — the offscreen stage timer | You need per-stage compose numbers without an export | `crates/or_render/tests/compose_stage_cost.rs` |
| Local macOS commands — build, run, bench, package | You need the command rather than the method | `docs/operations/local-macos.md` |

## Measure on an idle host, and say so

A loaded host understates throughput by more than 2×. During the 2026-11-11
session the same binary on the same project produced 66 fps WebM while a renderer
held 153 % CPU at load average 7.7–8.4, and 94–102 fps once the host was idle; a
libvpx ceiling that had been recorded as "12 s" was 5.17 s when re-taken idle. The
whole-project macOS pairs in `docs/reference/export-performance.md` were re-taken
idle for this reason.

Rules that follow:

- Record `uptime` (or the load average) next to any row you intend to compare.
- Quit other work before a measurement series; a single run on a laptop is not a
  baseline.
- Re-take both sides of a comparison on the same idle condition, back to back.
  Numbers captured in different conditions are not a before/after pair.

## Method

- **Export throughput**: `cargo test -q -p or_app_bridge --release --lib
  export_media_benchmark --no-run`, then run the binary with
  `OR_BENCH_SOURCE`/`OR_BENCH_FRAMES`. The same binary drives inline and pipelined
  WebM (`OR_EXPORT_PREP=inline` selects the serialized path) and cached and
  streaming export audio (`OR_EXPORT_AUDIO=streaming` forces the block mixer), which
  is what makes a paired comparison possible. Both switches are read once per
  process, so each side of a pair is a separate run of the same binary rather than
  two modes inside one run.
- **Stage ladders**: the writer records per-frame `render`, `compose`, `decode`,
  `encode`, `wait` and `frame` timings; medians plus p95 are the reporting shape.
  Take the ladder before optimizing — it names the stage, and guessing has been
  wrong here.
- **Compose only**: `cargo test -q -p or_render --release --test compose_stage_cost
  -- --ignored --nocapture --test-threads=1`.
- **Process sampling**: `sample` gives the real thread inventory. Instruments Time
  Profiler attached to the export bench produced only harness and poll-loop stacks
  and named nothing useful — an experiment recorded as rejected.

## Stage ladder at `d2338eba` (600 frames, 1080p Quality)

| Profile | fps | Dominant stages (median) |
|---|---|---|
| MP4 | 139.8 | `render` 5.34 ms (`decode` 4.81) → `wait` 2.46 → `encode` 0.26 |
| MKV | 156.3 | `render` 3.86 (`compose` 3.52), `encode` 3.60, `wait` 0.02 |
| WebM | 102.4 | `encode` 8.06 (p95 11.02), `render` 4.69 (`compose` 4.21), `wait` 0.002 |

The WebM writer reaches **88 % of libvpx on its own**: app 5.857 s against a
libvpx CLI 5.167 s at 10 threads on the same frames. There is no large win left in
the writer's own code; the remaining gap was RGBA→YUV420P conversion, and that gap
was the build: 4.63 ms/frame in the `--disable-asm` prefix against 1.63 ms with
asm. Those rows were taken at `d2338eba`, before the flag was removed on
2026-11-12, so treat them as pre-change numbers.

## Preview

At `d2338eba` the reader holds 30 fps: 29.98/29.99/30.00 across the three preview
rows, tick p95 8.2–10.6 ms, `composite` 4.45 ms with `rb_gpu_wait` 1.55,
`preview_render` p99 18.0 ms, seek p50 27.1 ms, scrub p50 11.3 ms. Readback here is
cheap (`rb_alloc` 0.013 ms, `rb_repack` 0.85 ms) — so on this host the preview tail
is composition, not copying.

## Known limits

- Preview and export share one `wgpu` device; concurrent render lanes serialise at
  `poll(PollType::Wait)` and measured slower than a single lane.
- Whole-project FFV1 is not byte-identical between runs (container timing
  metadata). Compare decoded video and audio hashes, not file bytes.
- FFmpeg shipped without SIMD until 2026-11-12 (`--disable-asm` forces `arch=c`).
  Conversion-heavy rows measured before that date are pre-change numbers and must
  be labelled as such; rows taken after it are 1.59×/2.28× faster on the writer
  and decode paths respectively, and the whole 9 142-frame project moved from
  170.2 to 243.4 fps in MP4 against a control prefix rebuilt with the flag
  ([2026-11-12-simd-build.md](../../../reference/performance/2026-11-12-simd-build.md)).

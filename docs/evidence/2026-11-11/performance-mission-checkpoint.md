# Performance mission checkpoint — 2026-11-11

Continues `docs/evidence/2026-11-10/local-perfection-checkpoint.md`. Base
revision `335fdd66015e214ef301556cfa0ffc9b3b3946e1`; this session's revisions are
listed under "Revisions and artifacts". Everything here is **local only**: no
push, no tag, no PR, no release, no CI or workflow change.

**Where this knowledge now lives.** This checkpoint is the dated record: the raw
runs, the trace output and the per-item status table. The durable copies are:

| Subject | Durable document |
|---|---|
| Audio mixer chunk index (`CachedAudioChunk.end` + `partition_point`) | `docs/specs/components/audio-mixer/spec.md`, `docs/reference/export-performance.md` ("Preview and audio at this revision") |
| WebM writer prep thread | `docs/specs/components/encoder/spec.md`, `docs/reference/export-performance.md` ("the writer thread was the WebM serializer") |
| Windows session-0 throttling | `docs/platforms/windows/performance/profiling.md`, `docs/operations/local-lab.md` |
| macOS host-load trap | `docs/platforms/macos/performance/profiling.md` |
| `--disable-asm` shipped-lane defect | `docs/specs/features/export/spec.md` (open defect), `docs/platforms/windows/performance/profiling.md` |
| Stage ladders per host | `docs/platforms/<os>/performance/profiling.md` |
| Rejected encoder, decode and copy experiments | `docs/reference/export-performance.md` ("Rejected at 2026-11-11, with the numbers") |
| Windows zero-copy texture, DEFERRED | `docs/platforms/windows/performance/profiling.md` |
| Debian real-device audio, UNVERIFIED | `docs/platforms/linux/performance/profiling.md` |

The workload is the owner's real project everywhere — `13.orproj`, 9 142 frames,
1920×1080, `Quality`, with its media. The 600-frame rows are the same project
truncated with `OR_PROJECT_BENCH_FRAMES`; they never replace a whole-project run.

## What this mission was asked to answer

Whether OR is limited by CPU execution, GPU execution, memory bandwidth, frame
copies, thread scheduling, queue starvation, synchronization, encoder
throughput or unnecessary serial dependencies — and to fix what the measurements
actually name, without chasing utilization numbers.

Two measurement traps decided most of the conclusions below, and both had to be
found before any number could be trusted:

1. **A Windows process started over SSH is throttled.** Same binary, same
   project, 600-frame MP4: 43.0–44.9 fps from the SSH session, 74.5–76.9 fps from
   the interactive desktop. Every Windows row in this document that is used for
   a conclusion was taken through `schtasks /IT`. The baseline in the handover
   (22.7 / 15.2 / 42.6 fps) was a session-0 row.
2. **A loaded macOS host understates throughput by more than 2×.** The first
   measurement pass ran while the machine carried other work (renderer at 153 %
   CPU, load average 7.7–8.4). The same binary produced 66 fps WebM under that
   load and 94–102 fps idle, and the libvpx ceiling moved from "12 s" to 5.17 s.
   The rows below are idle-host rows, and the macOS whole-project pairs were
   re-taken for this reason.

## Revisions and artifacts

| Host | Revision | Binary | Project |
|---|---|---|---|
| macOS M5 | `d2338eba` (code identical since `51d4a17f`) | `target/release/deps/or_app_bridge-cdfcac6acc1d71f7`, SHA-256 `1905d2428838d1f997579d60a86b526f091c9219e29a63cc15fa38fa60efc92c` | `13.orproj` SHA-256 `baba6bf704ff7451cc35252616f07380611271b0f3645f58cd2e37d9c89b97b7`; media `13.mp4` SHA-256 `ae1a52f88c450586a3b94bc5507274d1b2a66655584afc5bda42d59fd837d86c`, 43 604 305 B |
| Debian i5-13500T | sources byte-identical to macOS `d2338eba` (verified by SHA-256 of `preview.rs`, `encoder.rs`, `decoder.rs`) | `target/release/deps/or_app_bridge-f7839a5b13481d07`, SHA-256 `1c622a3e77c3285b274ca455f03dd0c5dee142e77959366038006a9ad57dfe97` | `13-debian.orproj` SHA-256 `790ecbf7387ad857abd7b68751a9e89f131b7cf88557c4981e0ae7fad24561f0` |
| Windows Core 5 120U | same sources; checked out, built and measured before the host went offline | `or_app_bridge-7d74178d25f49b31.exe`, SHA-256 `D403C0FA2C233591C3B6A0AE1F688FC00CD6ED8F89AD04490FB6724FB92EF947` | `13-win.orproj` |

Commits, in order:

- `72fbeae1` perf(audio): index cached chunks instead of scanning the timeline per block
- `6efd218c` perf(preview): trace decoder open and per-request decode
- `51d4a17f` perf(export): convert the next frame while the encoder encodes this one
- `905e2fbf`, `d2338eba` docs(perf): the writer-thread fix and its corrected numbers
- `99688365` docs(lab): record the Windows session-0 throttle

FFmpeg/encoder identity actually used, not inferred from the profile name:

| Host | FFmpeg build | Encoders opened by the app |
|---|---|---|
| macOS | `8.1.3 --disable-asm --enable-videotoolbox --enable-libvpx --enable-libopus --enable-shared` | `ffv1`, `libvpx-vp9` (v1.17.0), `h264_videotoolbox` |
| Debian | `8.1.3 --disable-asm --enable-vaapi --enable-libvpx --enable-libopus --enable-libx264` | `ffv1`, `libvpx-vp9`, `h264_vaapi` (Video engine active) |
| Windows | `8.1.3 --enable-asm --enable-mediafoundation --enable-nvenc --enable-libvpx` (local asm prefix `C:\orb\tmp\ffmpeg-8.1.3-asm-install`; `avcodec-62.dll` SHA-256 `FE2B099E…BC09637C`) | `ffv1`, `libvpx-vp9`, `h264_mf` — and the MFT identity logged as `H264 Encoder MFT`, i.e. the **software** Media Foundation encoder |

## Headline result

Whole project, 9 142 frames, one identical revision. Windows rows are
interactive-session rows; macOS rows are idle-host rows.

| Machine | FFV1/MKV | WebM/VP9 | MP4/H.264 |
|---|---:|---:|---:|
| macOS M5 | 152.0 / 155.4 fps | 83.6 / 79.7 fps | 171.0 / 175.9 fps |
| Debian i5-13500T | 66.6 / 66.5 fps | 54.0 fps | 93.6 / 90.0 fps |
| Windows Core 5 120U | 44.1 / 43.9 fps | 30.8 / 30.8 fps | 86.9 / 86.3 fps |

Against the handover baseline (`macOS 128.6 / 30.2 / 79.0`, `Debian 66.6 / 35.8 /
88.5`, `Windows 22.7 / 15.2 / 42.6`):

- **WebM improves on every host**: macOS 30.2 → 83–94, Debian 35.8 → 54.0,
  Windows 15.2 → 30.8. That is the one change in this session that moved a
  user-visible profile, and it came from removing a serialized conversion, not
  from tuning the encoder.
- **MKV and MP4 are unchanged in code.** The apparent gains against the handover
  are measurement-environment corrections (idle macOS host, interactive Windows
  session), not throughput that this mission created. Both profiles were measured
  and both were left alone, because their traces do not name a fixable serial
  stage of the same kind.

## Bottleneck ranking, per machine and profile

Traced stage medians at 600 frames. `frame` is the writer loop's per-frame wall
time, so the dominant stage is the one that owns `frame`.

### macOS M5 (`139.8` MP4, `156.3` MKV, `102.4` WebM fps at 600 frames)

| Profile | Ranking, first is limiting |
|---|---|
| MP4/H.264 | 1. `render` 5.34 ms (`decode` 4.81 inside it) 2. `wait` 2.46 ms on the render-ahead channel 3. `encode` 0.26 ms — VideoToolbox is effectively free |
| MKV/FFV1 | 1. `render` 3.86 / `compose` 3.52 ms 2. `encode` 3.60 ms 3. `wait` 0.02 ms — a balanced two-stage pipeline, nothing serial |
| WebM/VP9 | 1. `encode` 8.06 ms (libvpx, p95 11.02) 2. `render` 4.69 / `compose` 4.21 ms 3. `wait` 0.002 ms |

The WebM writer now runs at **88 % of what libvpx alone achieves on the same
content** (app 5.857 s against CLI 5.167 s at 10 threads for 600 frames), so the
remaining headroom on this host is inside libvpx plus the `--disable-asm`
conversion. That conversion is 4.63 ms/frame in the shipped build against
1.63 ms with asm — a packaging item, not a code item.

### Debian i5-13500T (`85.9` MP4, `63.3` MKV, `51.3` WebM fps at 600 frames)

| Profile | Ranking, first is limiting |
|---|---|
| MP4/H.264 | 1. `decode` 10.03 ms (software H.264 with `--disable-asm`) 2. `wait` 5.88 ms 3. `encode` 2.23 ms on the VAAPI Video engine |
| MKV/FFV1 | 1. `render` 15.69 / `compose` 13.37 ms 2. `encode` 10.75 ms 3. `wait` 4.70 ms |
| WebM/VP9 | 1. `encode` 16.94 ms (p95 22.54) 2. `render` 16.17 / `compose` 13.77 ms 3. `wait` 0.001 ms |

Debian's `compose` is co-dominant with `encode`, unlike macOS — the UHD 770 is a
single render engine and `intel_gpu_top` shows it at **89.9 % busy** during an
FFV1 export while 0 % of the Video engine is used. `perf stat` on the same run
measured **5.86 CPUs utilized of 20 threads**, IPC 4.40 (P) / 3.68 (E) and 62.4 %
cache misses — i.e. the host is not CPU-starved; a GPU-bound compositor and a
serialized encoder are the two limits.

### Windows Core 5 120U (`64.5` MP4, `41.8` MKV, `21.0` WebM fps at 600 traced frames; whole-project 86.9 / 44.1 / 30.8)

| Profile | Ranking, first is limiting |
|---|---|
| MP4/H.264 | 1. `decode` 12.09 ms (p95 29.58) 2. `render` 12.70 ms 3. `encode` 3.23 ms — the software MF MFT is not the limit |
| MKV/FFV1 | 1. `encode` 20.43 ms 2. `frame` 20.66 ms — writer-bound, the encoder is the frame 3. `decode` 6.10 / `compose` 6.08 ms |
| WebM/VP9 | 1. `encode` 42.88 ms (p95 60.78) 2. `frame` 43.68 ms 3. `render` 14.72 ms |

Two Windows facts matter more than the ranking:

- **The MP4 path uses no hardware encode engine.** `engtype_3d` showed 4.9–5.1 %
  and there was no `engtype_video_encode` activity at all during an MP4 export.
  Forcing `hw_encoding=1` produced an 8.7× larger file (22 668 163 B against
  2 602 736 B) and, at the CLI, a 352 ms "encode" that wrote **0 bytes** — the
  hardware MFT path is broken in this build, so it is rejected rather than tuned.
- **VP9 on this CPU scales badly, and that is a libvpx property, not an OR
  defect.** The same libvpx CLI drops from 19 745 ms at 1 thread to 10 140 ms at
  12 threads — a 1.95× return on 12 threads, on a 2P+8E part. The app is at
  30.8 fps whole-project against a 49.4 fps isolated encoder ceiling, so roughly
  a third is contention, and the rest is what libvpx does on this silicon.

## Preview ranking, per machine

Untraced rows at `d2338eba`. All three hosts hold 30 fps on the 30 fps sequence;
the differences are in the tail, not the mean.

| Host | fps | tick p95 | seek p50 | scrub p50 | Top remaining bottleneck |
|---|---:|---:|---:|---:|---|
| macOS M5 | 29.98 / 29.99 / 30.00 | 8.2–10.6 ms | 27.1 ms | 11.3 ms | `composite` 4.45 ms median with `rb_gpu_wait` 1.55 of it; `preview_render` p99 18.0 ms |
| Debian i5-13500T | 29.87 / 29.98 / 29.90 | 16.6–21.4 ms | 60.5 ms | 28.8 ms | GPU compositing on the single UHD 770 render engine, then `decoder_frame` |
| Windows Core 5 120U | 29.44 / 29.88 / 29.90 | 21.8–28.0 ms | 129.1 ms | 73.4 ms | `decoder_frame` (mean 10.43, p99 69.13, max 109.76 ms) — cold-source decode after a seek |

Traced Windows preview stages (interactive, n = 1858): `decoder_open` 9.22 ms
(9.8s of one-off opens), `decoder_frame` 10.43 ms, `composite` 6.80,
`rb_repack` 2.71, `rb_gpu_wait` 1.04, `rb_alloc` 1.06, `preview_publish` 2.17,
`preview_render` 17.77 (p99 80.18). So the Windows preview gap is **decode of a
just-seeked source**, not the copy path: publish is 2.17 ms and the whole readback
plus repack is under 5 ms, whereas a cold seek can spend 70–110 ms inside
`frame_at`.

The macOS readback is cheaper on every axis (`rb_alloc` 0.013 ms, `rb_repack`
0.85, `rb_gpu_wait` 1.55) and publish is 1.19 ms, so the same design is not the
problem — the difference is the cost of a decode there (1.24 ms) against Windows
(10.43 ms) and the hardware it runs on.

## Audio

The one real-time defect this mission fixed. `mix_audio_window_cached` scanned
all 93 clips and ~27 000 cached chunks for every 10 ms block, so the cost was a
fixed ~5 ms per block regardless of block size — over half the deadline before
any sample was mixed.

Fix: `CachedAudioChunk` carries its `end`, and the mixer uses
`partition_point` to start at the first chunk that can overlap the block and
stops at the first chunk that starts after it. The mix is bit-identical.

| Host | Mix mean before | Mix mean after | Max before | Max after | Overruns |
|---|---:|---:|---:|---:|---|
| Windows | 5.633 ms | 0.021 ms | 18.701 ms | 0.329 ms | 7 → 0 |
| macOS | 0.829 ms | 0.005–0.006 ms | 3.300 ms | 0.081 ms | 0 → 0 |
| Debian | 1.000 ms | 0.007 ms | 5.590 ms | 0.079 ms | 0 → 0 |

Windows was re-measured **under load** (preview benchmark plus three concurrent
audio runs): mean 0.022–0.024 ms, max 7.407 ms, **0 overruns across 91 413
blocks**. The remaining max spikes are scheduler/DPC interference on the block
boundary, not mixer work — the mixer no longer has unbounded work to do.

Debian caveat: this host has no output device, so its audio rows are mixer and
cache rows. `errors=1200` in the Debian preview output is one
`could not inspect audio output device` message per tick, not a decode failure.
A null-sink run would still not be evidence of real-device continuity, so
**real-device audio on Debian stays UNVERIFIED**.

## Experiments attempted

### Retained

| # | Hypothesis | Change | Measured result |
|---|---|---|---|
| 1 | The audio mixer rescans the timeline per block | `CachedAudioChunk.end` + `partition_point` (`72fbeae1`) | Windows 5.633 → 0.021 ms, 7 overruns → 0; bit-identical mix |
| 2 | The writer thread serializes conversion and encode | prep worker converts frame N+1 while the writer encodes N (`51d4a17f`) | WebM 600 frames macOS +36 % (72.8→100.5 fps), Debian +47 % (36.0→53.1), whole project macOS 73.3→83.6, Debian 37.0→54.0; decoded video/audio hashes identical on all three profiles |
| 3 | Seek cost is invisible in the preview trace | `decoder_open` / `decoder_frame` stages (`6efd218c`) | Named Windows' cold-seek cost: `decoder_frame` p99 69 ms, max 110 ms; tracing costs ≈0.15 ms/frame |

### Rejected, with the reason

| # | Experiment | Result | Why it was rejected |
|---|---|---|---|
| 1 | u32-masked RGBA→BGRA swap in `publish_rgba` | Windows 6.369 ms against 4.665 baseline | Two passes beat one branchy pass nowhere; publish is memory-bound |
| 2 | Scan-once-for-opaque + branchless swap | Windows 6.483 ms, macOS 1.687 ms | Same, worse |
| 3 | Single contiguous readback copy when rows are already tight | `rb_repack` 3.812 vs 3.806 ms | Page faults dominate, not the per-row calls |
| 4 | Decoder packet prefetch (`in_flight` queue) | Windows MP4 43.0 → 44.3 fps, Debian/macOS unchanged | Inside run spread in the real project; the isolated bench gain did not survive contention |
| 5 | Slice-threaded decode | macOS 123.9 vs 146.9 fps; Windows 35.5 vs 43.6 fps | Slower on both; FFV1 advertises frame+slice but slice loses here |
| 6 | VP9 `tile-columns` 3/4, `threads` 8 | Windows 15.3–16.3 fps, identical bytes; macOS/Debian noise or worse | Encoder is already at its practical ceiling with the shipped settings |
| 7 | FFV1 slices 4/8/16 | Windows s16 +3.4 % but file 28 603 524 → 28 151 141 B; others noise | A faster file that changes the slice layout and size is not a free win |
| 8 | `h264_mf` with `hw_encoding=1` | 22 668 163 B against 2 602 736 B in-app; 0 bytes at the CLI | Hardware MFT path is broken in this build |
| 9 | Exact-target fast path in `frame_at` | Windows seek p50 249.0 vs 260.2, scrub 118.5 vs 119.1 | Inside spread; `av_seek_frame` usually lands before the target, so the look-ahead decode is still needed |
| 10 | `OR_DECODE_THREADS` sweep (2/4/6/auto) | seek 358.5 / 232.1 / 202.7 / 249–260 ms; scrub 279.4 / 143.5 / 122.4 / 118.5 | Auto wins on scrub, and 6 threads is a 7-sample seek number; no scheduling change adopted |
| 11 | Instruments Time Profiler on the export benchmark | Only harness and poll-loop stacks; `sample` gave the real thread inventory | The app's own stage traces answer the question; the system trace added nothing and perturbed the host |

Not repeated, per the mission brief: hardware decode with CPU copy-back,
arbitrary queue-depth increases, the reverted RGBA readback queue, the reverted
publish-lock change, the release-only row copy, proxy/staged caches, and native
Metal/VAAPI adapters that do not remove a measured bottleneck.

## Quality verification

- Lossless (MKV/FFV1): decoded video and audio hashes identical between the
  inline and pipelined arms — video `bd1386bf9bbf65eedd07f2ee93f74cff`, audio
  `e24213d280c1f7e44e51df5735347175`; chroma untouched (BGRA path, no RGB→NV12).
- Lossy (MP4, WebM): decoded hashes identical — MP4 video
  `5ec58d5bf89d52d2eb9cdad0d99b46c5`, audio
  `f4b6875752965bacc88f73ea4581fffe`; WebM video
  `83388b57edda197bda0d8b6cbf33168f`, audio
  `3e09566a45c4b950943f4281ba677109`.
- Encoded sizes identical at 120 frames (212 941 / 5 554 845 / 470 643 B) and
  whole-project byte counts unchanged on all three hosts (WebM 16 315 944 /
  16 316 418 / 16 316 417; MKV 624 685 110 / 624 700 149 / 624 700 168; MP4
  50 988 432 / 55 958 519 / 42 777 751).
- Whole-project FFV1 files are not byte-identical between runs because container
  timing metadata differs; decoded pixels and audio are the gate, and they match.

## Gates

All of the following pass at `d2338eba` (and unchanged by the two docs commits):

```
cargo fmt --all -- --check
cargo clippy -q --workspace --all-targets -- -D warnings
cargo test -q -p or_media -p or_core -p or_tools -p or_cli
cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub   # 637 passed
bash scripts/check-repo.sh                                            # 1042 tracked files
```

One pre-existing failure, unrelated and present at `335fdd66` as well:
`api::external_tools::tests::a_job_that_needs_a_file_says_which_file` panics at
`crates/or_app_bridge/src/api/external_tools.rs:281` ("a job that needs nothing
must not ask for a file") because `crates/or_core/src/external_tools.rs:334+`
gives ffmpeg `input: Some(JobInput)` since `a6fde07a`. It was confirmed by
stashing this session's changes and re-running.

## Local-only work versus what a user receives

| Item | Status |
|---|---|
| Audio chunk index | **Local code, in the tree.** Users get it from any build of this revision. |
| Prep/encode overlap | **Local code, in the tree.** WebM win on all three hosts. |
| Windows asm-enabled FFmpeg | **Not automatic.** `.github/workflows/platform-verification.yml:23-40` still passes `--disable-asm`, and `scripts/build_windows_ffmpeg.sh` reads its configure args from there. The asm prefix used for the Windows rows is a local build; a shipped Windows build does not get its 33.9 → 4.3 ms/frame decode. This is the single largest unshipped win. |
| macOS/any `--disable-asm` runtime | Same lane, same gap: the RGBA→YUV420P conversion is 4.63 ms in the shipped build against 1.63 ms with asm. |
| `h264_mf` hardware MFT | **Rejected**, needs rate-control work before it can even be considered. |
| Debian real-device audio | **UNVERIFIED** — the host has no output device; mixer rows only. |

## Per-item status

| Item | Status |
|---|---|
| Three-machine baseline at one revision | **PASS** — `d2338eba`, sources verified byte-identical macOS/Debian, Windows built from the same sources before it went offline |
| Export bottleneck ranking, all hosts and profiles | **PASS** — stage traces above |
| Preview bottleneck ranking, all hosts | **PASS** — macOS/Debian/Windows rows above |
| Audio overruns on Windows | **PASS** — 7 → 0, and 0 under concurrent load |
| Audio on Debian against a real device | **UNVERIFIED** — no device on the host |
| VP9 encoder ceiling and option sweep | **PASS** with a negative result — shipped settings are already the ceiling; changes rejected |
| FFV1 slice/thread sweep | **PASS** with a negative result — slice layout changes file size for ≤3.4 %; not adopted |
| H.264 runtime encoder identity per host | **PASS** — VideoToolbox on macOS, VAAPI Video engine on Debian, software `H264 Encoder MFT` on Windows |
| Windows hardware encode | **FAIL** — the hardware MFT writes 0 bytes at the CLI and an 8.7× file in-app; needs vendor-side rate-control work |
| CPU parallelism / worker-pool audit | **PASS** — the serialized writer was found and removed; no pool or affinity change was justified by measurement |
| Memory/copy audit | **PASS** — publish 2.17 ms, readback+repack < 5 ms on Windows; the earlier copy experiments are recorded as rejected with their numbers |
| Windows zero-copy texture path (D3D11/DXGI shared handle into Flutter) | **DEFERRED** — the measured bottleneck is decode after a seek (p99 69–110 ms), not the 2.17 ms publish plus readback, so a zero-copy presenter would not remove the named cost; Impeller DXGI reports would also need a stability demonstration that the host cannot currently run |
| Windows asm FFmpeg in the shipped lane | **BLOCKED** on an external workflow change; local build measured |
| Final three-machine release benchmark at one revision | **PASS** for the rows above; the Windows rows were taken before the host went offline, and a re-run would be a repeat of the same binary and sources |
| Instruments/GPUView/perf system telemetry | **PASS (partial)** — `perf stat` and `intel_gpu_top` on Debian, Windows GPU engine counters and `% Processor Performance`, macOS `sample` thread inventory. Instruments Time Profiler and GPUView did not add evidence over the app traces for this workload. |

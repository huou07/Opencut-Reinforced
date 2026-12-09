# Quality Bar

Last reviewed: 2026-11-12

Scope: the attributes OR holds itself to, how each is measured, and which gaps
are known. The current runtime target is the local macOS app on the owner's M5
MacBook Air; older Linux/hosted numbers are historical, not a current baseline.

## Real 1080p footage goes through a session and comes out intact (2026-12-02)

Every end-to-end builder in this repository uses generated fixtures — colour bars, `testsrc2`, a
16×16 probe file. They prove the pipeline; they do not prove it against footage with real motion and
real compression. Driven by hand at `b9854fce`: a 12-second 1920×1080 H.264 file imported, placed as
one clip at 30 fps, exported through a session.

    out.mp4: codec_name=h264 width=1920 height=1080 nb_read_frames=360
             audio codec_name=aac channels=2
             frame 180 → cb547e64…   frame 181 → 37f2a874…

Two ADJACENT frames hashing differently is the claim that matters: a still-image export passes a
frame count and fails that. `export start` returned in 1.521 s with a 15 187 583-byte file — that is
the submit, not the encode, and no speed is claimed.

Page: `docs/evidence/2026-12-02/a-real-1080p-export-through-the-session.md`.

## A 2 000-clip project opens in 9.7 ms and a clip page costs 0.01 ms (2026-12-02)

Measured on the Debian host at `51a5cb96`, release, median of five:
`OR_PROJECT_OPEN clips=2000 bytes=4523790 decode=9.70ms page=0.01ms`. Decoding a 4.5 MB document
is **9.70 ms**; answering the first page of 100 clips is **0.01 ms**, because paging slices a `Vec`
it already holds. The same open through the CLI is 15.1 ms — decode plus process start and the file
read.

**The first measurement of this was wrong.** `target/debug/or` answered the same question with
126 ms, and two different verbs answering identically is what identified the cost as the LOAD; the
126 was the DEBUG build (the codec is a serde derive over a deeply nested document). Release is
15.1 ms, a factor of nine. Nothing was optimised: 9.7 ms to open a project at this size is not a
stutter, and the number that would have argued for work was an artefact of the binary.

Not claimed: the fixture's clips are TEXT clips, so a document of 2 000 MEDIA clips — larger per
clip — is unmeasured; and nothing here measures the window's widget tree, ruler or painter, which
are Flutter costs. Lane: `crates/or_core/tests/project_open_cost.rs` (`#[ignore]`, release). Page:
`docs/evidence/2026-12-02/what-a-big-project-costs.md`.

## A preview snapshot costs 20 µs with scopes and 0.09 µs without (2026-11-16)

Measured on the M5 at `160e4058`, 2 000 calls after 50 warm-ups, building the whole
`ProjectPreviewStateView`: **0.09 µs** without the scope payload, **20.16 µs** with
it. The payload is 37 888 `u32`s (**151 552 bytes**) and the viewer ticks at 16 ms,
so the scopes cost **0.126 %** of the tick and **1.26 ms of CPU per second**.

Deliberately not changed: making the payload conditional would add a second piece
of state to keep in step with a panel that can be opened at any moment, to save a
thousandth of a frame budget. Two lanes in
`crates/or_app_bridge/src/api/project_preview.rs` keep the numbers visible — one
pins the payload size, one prints the per-call cost. Evidence:
`docs/evidence/2026-11-16/preview-snapshot-cost.md`.

## A lane found three mount defects in one session, so the diff is now a lane (2026-12-06)

Three increments this session fixed the same defect shape: a widget that draws a control
only when its callback ARRIVED was mounted twice, and the second mount omitted an argument.
`SequenceContentsPanel` had no `onRemove`/`onAskTitle`/`onAskCaption` on the compact sheet
(§69), no `onEditOutput` on the desktop rail (§70), and `_EditorToolPanel` had no
`onEnsureTrack` on the sheet (§71) — each one a control or a sentence that existed on one
mount and not the other, with the same build, the same file and the same project.

`apps/or_app/test/mount_drift_test.dart` is that diff on every commit: 118 widget classes
carry `on…` constructor parameters, 8 are mounted with differing sets, and 6 records explain
why those are deliberate. Each record states the exact set a mount omits, so it cannot hide
a newly dropped callback on a class it names. The cost is a 2-second source scan in the
widget lane, no new dependency, and no runtime change.

What it does NOT cover, recorded so the next reader does not over-trust it: a callback that
reaches a mount and is dropped one level lower, and whether the argument's VALUE is the right
one. It closes the hole three defects came through, not every hole of that shape.

## The same budget, once on three hosts at one revision (2026-12-08)

`python3 scripts/bench_quality.py` ran to a verdict on Debian 13 and on macOS 27.2.1
(Apple M5, 10 cores) from the same commit `733d2434`, with every row PASS on both. The
thresholds were not touched to make that true; the only rows that ever needed a
per-host ceiling (APFS and NTFS publish costs, `command.create` and `command.import`)
carry one recorded earlier, and each printed which baseline it used.

**Windows produced no usable comparison and the table says so.** Two attempts on
`win11` from the same commit failed for two different, unrelated reasons, and neither
is a product regression:

- The first ran while that host's own gate was still in `flutter-tests`, so
  `motion-scene-profile` measured rasterise p50 175.172 ms against its 60 ms Windows
  ceiling. A breach beside a contended host is a measurement to repeat, not a result.
- The second had no FFmpeg prefix configured, so `cli-cold-start` exited `3221225781`
  (`STATUS_DLL_NOT_FOUND`) — the built `or.exe` links the pinned FFmpeg's DLLs, and
  `scripts/bench_quality.py` only appends that prefix's `bin` when `FFMPEG_DIR` names
  it. The remaining rows then answered "the prebuilt … binary is older than its
  inputs", which is the honesty check working rather than a measurement.

**Windows now measures, and the paragraph above is what it took.** Both of those failures were
environmental, and each had exactly one cause: the host's six prebuilt test binaries were older than
their inputs (the script's own UNVERIFIED text names the `cargo test … --no-run --locked` command
that settles each), and `FFMPEG_DIR` has to name `C:/orb/tmp/ffmpeg-8.1.3-install` because the
built `or.exe` links that prefix's DLLs and `scripts/bench_quality.py` only appends a prefix it can
find. Run solo on 2026-12-08 at `7ecf7241` (Intel Core 5 120U, 12 logical cores), **30 of 31 rows
measure and pass**; the 31st was a budget defect, fixed below, not a product one.

| Row | Debian 13 (i5-13500T, UHD 770) | macOS (M5, Metal) | Windows 11 (Intel Core 5 120U, Intel Graphics) |
|---|---|---|---|
| `cli-cold-start` | 3.4 ms best | 5.3 ms best | 78.0 ms best |
| `ffmpeg-export` | 53.4 ms best | 20.1 ms best | 63.3 ms best |
| `export-throughput` | 187 fps | 521 fps | 158 fps |
| `command.create` p95 | 0.071 ms | 9.055 ms (APFS publish) | 4.497 ms (NTFS publish) |
| `command.import` p95 | 3.604 ms | 12.259 ms | 55.766 ms |
| `command.add_clip` p95 | 0.033 ms | 0.031 ms | 0.046 ms |
| `project-save` p95 | 18.310 ms | 22.249 ms | 93.460 ms |
| `project-open` p95 | 11.317 ms | 14.589 ms | 45.668 ms |
| `command.audio_cleanup` p95 | 203.868 ms | 230.605 ms | 257.930 ms |
| `command.slide` p95 | 0.666 ms | 0.375 ms | 2.185 ms |
| `motion-rasterize-frame` p95 | 53.739 ms | 53.691 ms | 253.931 ms |
| `motion-scene-profile` p50 | 83.982 ms | 25.749 ms | 105.700 ms |
| `render-frame-time` p95 | 1.631 ms (Intel UHD 770/Vulkan) | 1.684 ms (Apple M5/Metal) | 1.157 ms (Intel Graphics/Vulkan) |
| `queue-priority` ratio | 1.29 | 1.07 | 1.08 |

What the comparison is worth, stated rather than implied:

- **`command.create` is 128× slower on macOS and that is the filesystem, not the code.**
  0.071 ms against 9.055 ms, because the command publishes the project atomically and
  APFS charges about 8 ms for that rename-and-flush against 0.07 ms on ext4. The row has
  carried a `Darwin` ceiling of 12 ms and a recorded 8.20 ms baseline since 2026-11-05;
  this run reproduced it inside 1 ms.
- **`motion-scene-profile` shows the opposite shape for the same reason it always has**:
  it is single-threaded CPU work in a release build, so the M5's clock wins 3.2× over the
  UHD 770 host, while `motion-rasterize-frame` — the debug-build row — comes out level.
- **`export-throughput` is 2.8× apart in ffmpeg's favour on macOS** (521 vs 187 fps) while
  `ffmpeg-export` itself is 2.7× faster there: the same VP9/Opus lane, a different
  libvpx build and a faster core.
- **`render-frame-time` is within 3 % across two completely different GPU stacks** (Metal
  on Apple silicon against Vulkan on Intel UHD 770), which is the one row that makes a
  claim about OR's own render path rather than the host. Windows measures 1.157 ms, the
  fastest of the three and the same claim on a third stack (Intel Graphics/Vulkan).
- **Every Windows row that reads the filesystem pays more, and `command.create` says why
  in one number**: 4.497 ms there against 0.071 ms on ext4 — NTFS charges for the atomic
  publish the same way APFS does, less than APFS's 9.055 ms and far more than ext4's
  0.07 ms. `project-open` 45.668 and `project-save` 93.460 are the same shape at file size.
- **Windows is the slowest host on `cli-cold-start` (78.0 ms against 3.4 and 5.3)** by
  more than an order of magnitude, and that is process startup on a host with a stricter
  loader, not OR: the same binary's in-process rows are the fastest of the three.

Recorded as a comparison, NOT as a platform claim: every number above is a debug build
except `motion-scene-profile`, an offscreen submission plus readback rather than
presentation, and the two hosts are different machines rather than different builds.
The Apple M5 figures repeat within 3 % of the 2026-11-05 run (`project-open` 14.6 vs
16.2 ms, `command.audio_cleanup` 230.6 vs 225.3 ms, `render-frame-time` 1.68 vs 1.80
ms), so the harness is stable enough for a before/after comparison on that host. The
Debian figures moved by more than a third on exactly two rows between two runs of the
same commit (`command.add_track` 0.017 → 0.030 ms, `command.add_clip` 0.057 → 0.033
ms), which is what two-hundredths of a millisecond looks like at forty samples: those
rows are a regression guard, not a comparison.

## Attributes

| Attribute | Target | Measured by | Gate |
|---|---|---|---|
| Correctness | acceptance journeys pass | `bash scripts/acceptance.sh` | acceptance |
| Correctness (source) | hygiene, docs, claims, core dependency boundary | `bash scripts/check-repo.sh` | verify |
| Performance | bounded local budget rows (process, command, project file, render frame, queue priority) on the named host class | `python3 scripts/bench_quality.py` | acceptance |
| Reliability | save/reopen, undo/redo, autosave and recovery in named journeys | widget + UI journeys | acceptance / hosted |
| Preview/export parity | the viewer's RGBA and the encoder's NV12 decode to the same picture (PSNR ≥ 30 dB, ink centroid within 0.5 px, black stays black) | `cargo test -p or_render --test preview_export_parity` — 62.60 dB on Apple M5 (Metal) and on Debian's Intel UHD 770 (Mesa) | local Rust lane |
| Accessibility / UX | 4.5:1 contrast on every fill a row of text can have, ≥11 px type, 24/44 px hit areas, keyboard alternatives | headless guards in [design/ux-invariants.md](../design/ux-invariants.md); `apps/or_app/test/color_contrast_test.dart` computes the ratios | widget tests |
| Security | no secrets tracked; dependency boundary enforced | `gitleaks detect`, `check_or_core_deps.py` | acceptance / hosted |
| Compatibility | macOS/Windows/Linux/Android hosted jobs | CI matrix | hosted |
| Maintainability | links resolve, current docs dated, claims resolve to a commit | doc and claim gates | verify |

## Performance discipline

A performance claim needs the workload, source/build, codec/backend, machine and
measured result. The recorded budget rows were measured on 2026-10-18 on an idle
Debian 13 (trixie) OptiPlex-class x86_64 host; do not reuse them as M5 numbers. Add a current Mac measurement only after recording
those fields.

### Local performance budget on macOS (2026-11-05)

`python3 scripts/bench_quality.py` now runs to the last row on this host after
two harness fixes: it takes the FFmpeg prefix from `scripts/bench_export.py` and
passes those libraries as a dyld *fallback* path (a forced path made a child
`ffmpeg` load the wrong libav set), and it keeps the caller's `PATH` (the shared
helper prepended the packaged `bin`, which shadowed the general-purpose `ffmpeg`
the clean-up fixture needs). `crates/or_core/tests/command_latency.rs` now earns
its fixture by writing it rather than trusting `-version`.

Rows on the MacBook Air M5, debug build, 200-clip project: `create` p95 8.07 ms,
`import` 35.7 ms, `project-save` 36.0 ms, `project-open` 16.2 ms,
`caption_import` 10.0 ms, `audio_cleanup` 225.3 ms, `split` 0.33 ms,
`ripple_trim` 0.55 ms, `slide` 0.45 ms, `render-frame-time` 1.80 ms (Metal),
`motion-rasterize-frame` 123.9 ms, `ffmpeg-export` 60.2 ms, export throughput
174 fps, queue-priority ratio 2.88.

`command.create` costs about 8 ms on APFS against the 5 ms ceiling set on the
Debian calibration host: 8.07 ms on this branch and 8.03 ms on unmodified `main`
at `2cf1b96`, so it is this host class's atomic-publish cost, not a regression.
The row now carries a measured macOS baseline (p95 8.20 ms, 2026-11-05) and a
12 ms Darwin ceiling, while the Debian figure stays 5 ms; `scripts/bench_quality.py`
prints `host run` with the machine it actually measured, because a run on a Mac
used to be labelled a Debian one. The default threshold was not raised — a
second platform got its own, with the measurement that justifies it.

`queue-priority` needed its sample count fixed before its verdict meant anything.
With 40 frames the row reported `FAIL` once (idle p95 1.55 ms, loaded 19.79 ms,
ratio 12.75) and `PASS` in the next run on the same idle sample (loaded 3.90 ms),
while loaded p95 never exceeded its own 33.3 ms budget. The gate compares two
noisy numbers, so a fast idle sample inflates the ratio without showing
starvation. `crates/or_render/tests/queue_priority.rs` now measures 120 frames
per phase (about three seconds more) and the criterion is unchanged. Three
consecutive runs: ratio 1.94, 5.99, 2.94 with loaded p95 3.00, 9.56, 4.56 ms —
still a wide spread on a machine that is also running a desktop, so the ratio is
reported per run and a single breach on this host is not by itself a starvation
claim. The budget itself stays as written.

### Performance budget on all three hosts (2026-11-06)

`python3 scripts/bench_quality.py` produced a verdict on macOS, Debian 13 and
Windows 11 from the same commit, which needed four harness fixes and one lane
correction. The budget rows were not re-tuned to make Windows pass where the
machine's hardware explains the number.

Harness fixes:

- `host_notes()` called `pgrep` unconditionally and crashed with
  `FileNotFoundError` on Windows; it is now guarded by `shutil.which`.
- Resetting `PATH` to the caller's made the FFmpeg DLLs unreachable, so
  `software_export.exe` died with `STATUS_DLL_NOT_FOUND` (3221225781). On Windows
  the configured prefix's `bin` is now **prepended**: a toolchain directory
  earlier on `PATH` can carry a different `avcodec-*.dll` and the loader then
  binds the wrong soname set first.
- `find_test_binary()` filtered candidates with `os.access(..., os.X_OK)`, which
  is a plain existence check on Windows, so it launched a `.pdb` and reported
  `WinError 193`. Candidates are now filtered by `.exe` on Windows and by
  `Path.is_file()` everywhere.
- `crates/or_core/tests/command_latency.rs` probed `PATH` for `ffmpeg` without
  the platform suffix, so it never found `ffmpeg.exe` and reported the row
  unverified even once a general-purpose helper was installed.

The lane correction: `crates/or_render/tests/queue_priority.rs` used to spin two
threads per logical core, which is not a burst OR can produce — the artifact
pool is bounded by `or_core::artifact_worker_count` (four workers on any host
with six threads, two below that) with a thirty-two deep queue. Saturating every
core measured the operating system's scheduler under an artificial denial of
service: Windows reported a 29.69 then 33.77 ratio with the loaded p95 at 49 and
54 ms, against 1.24 on macOS and 2.68 on Debian running the same code. The policy
now lives in `or_core` (the bridge delegates to it, so the app and the lanes
cannot drift) and the lane saturates the real pool with twelve jobs waiting
behind it. Windows then measured ratio 1.43 with loaded p95 2.55 ms, macOS 1.08
and Debian 1.27. The 6.0 ratio and 33.3 ms loaded budget were left as written.

| Row | macOS (M5) | Debian 13 (20 cores) | Windows 11 (10 cores, 12 threads) |
|---|---|---|---|
| `cli-cold-start` | 1.6 ms | 3.8 ms | 9.3 ms |
| `ffmpeg-export` | 60 ms | 46 ms | 67.8 ms |
| `export-throughput` | 174 fps | 168 fps | 147 fps |
| `motion-rasterize-frame` | p95 66.6 ms | p95 60.5 ms | p95 326.3 ms |
| `render-frame-time` | p95 1.71 ms (Metal) | p95 2.36 ms (UHD 770) | p95 1.67 ms (Intel Graphics) |
| `queue-priority` ratio | 1.08 (4 workers) | 1.27 (4 workers) | 1.43 (4 workers) |
| `command.import` | p95 3.1 ms | p95 40.7 ms | PASS — the row pins the helper this build ships (ten shared libraries, 2.5 ms) instead of the distribution's `/usr/bin/ffprobe` (212 libraries, 38.8 ms); the old figures measured the host's helper |

`motion-rasterize-frame` is single-threaded CPU work, so it tracks clock speed
rather than core count. The Windows host's own firmware reports
`MaxClockSpeed 1400` MHz with no sustained boost, and the same lane encodes the
PNG at 400 ms there against 105 ms on the M5. That row now carries a recorded
Windows baseline (p50 270.0, p95 317.0 ms, 2026-11-06) and a 450 ms Windows
ceiling, while Debian keeps 250 ms — the same shape of decision as the APFS
`command.create` row, and the default was not raised.

Two more rows turned out to be host class rather than a regression, and both are
recorded as a Windows baseline with a Windows ceiling while Debian keeps its own:
`command.create` (p95 5.998 ms against the 5 ms Linux figure — a 256 KiB
flush-and-rename probe costs p50 4.0 / p95 20.7 ms on that volume by itself, the
same effect that already gave Darwin a 12 ms ceiling) and `command.import`
(p95 64.4 ms against 60 ms, and 34-36 ms when the host is quiet — the row starts
`ffprobe` once per import, and process creation plus Defender's scan of every
freshly copied source dominates it). Both ceilings are 12 ms and 120 ms: the
measured baseline with headroom, printed next to the run as "Windows row".

`command.*` stays unverified on Windows: the row needs a helper that can write a
lavfi fixture, and neither the pinned export prefix (built with no lavfi
sources) nor a general-purpose FFmpeg package could produce the tone on that
host. The row says so instead of reporting a number it did not measure.

### Cross-platform export benchmark (2026-11-05)

- Workload: `python3 scripts/bench_export.py --frames 90` — 90 frames of
  1920×1080 at 30 fps decoded from one 6.02 s H.264/AAC fixture, composited, and
  written through each of the three profiles by the bridge test
  `export_media_benchmark` (`OR_BENCH_MODE` selects decode-only or render-only).
- Rows: `decode.<profile>` is source decode; `render.<profile>` is decode plus
  composite and readback; `full.<profile>` is the whole export including encode
  and mux.
- macOS: MacBook Air M5 (10 CPU cores, 8 GPU cores, 16 GB), release build,
  VideoToolbox H.264, wgpu Metal, libvpx VP9, FFV1.

| Row | macOS | Debian 13 (20 cores, no GPU) | Windows 11 (12 cores, Intel GPU) |
|---|---|---|---|
| decode mp4 | 335.2 fps | 157.4 fps | 63.2 fps |
| render mp4 (NV12) | 96.3 fps | 29.3 fps | 17.7 fps |
| full mp4 | 87.0 fps (3.71 MB) | not measurable on that host — its local FFmpeg prefix was built without any H.264 encoder | 14.7 fps (4.31 MB), Media Foundation `h264_mf` |
| render webm/mkv (packed RGBA) | 156.5 fps | 43.2 fps | 32.8 fps |
| full webm | 23.6 fps (6.96 MB) | 13.1 fps (6.97 MB) | not measurable on that host — its benchmark FFmpeg build has no libvpx VP9 encoder |
| full mkv | 21.9 fps (153.4 MB) | 14.2 fps (152.8 MB) | 5.4 fps (140.6 MB) |

Two findings that shaped the code: the NV12 readback path used to allocate two
textures and a staging buffer per frame and wait on the GPU twice, which cost
about 1.5× against the packed-RGBA path; pooling those allocations and issuing
one submit and one wait per frame recovered 7% (89.7 → 96.3 fps render,
81.3 → 87.0 fps full export on macOS). VP9 stays software everywhere, bounded by
`VP9_MAX_THREADS = 16` with `row-mt=1`.

The Windows host has no FFmpeg package on it, so these rows come from a purpose
built FFmpeg 8.1.3 configured for this machine only (`--toolchain=msvc` driven by
compiled clang, encoders `aac`, `h264_mf`, `ffv1`, `pcm_s16le`, muxers `mp4`,
`matroska`). That is why the WebM row is missing there: building libvpx needs a
CMake-generated Visual Studio build this host cannot produce, so VP9 is absent
from the measurement build although the shipped Windows package carries it. The
same ~1.9× NV12 penalty appears on all three hosts (96.3 vs 156.5 fps on macOS,
29.3 vs 43.2 on Debian, 17.7 vs 32.8 on Windows), which is the cost of the two
extra fullscreen passes and the readback, not of allocation.

### MotionScene materialisation on the local host (2026-10-27)

- Workload: the ignored `measures_materialisation_throughput_at_a_named_canvas`
  scene — a 24-line Rust sample, 640×360 at 10 fps, 88 frames.
- Source/build: `or_app_bridge` the commit that parallelised the motion sweep,
  release profile.
- Codec/backend: FFV1 in Matroska, software encode, CPU rasteriser.
- Machine: MacBook Air M5 (Mac17,3), 10 CPU cores (4 performance, 6 efficiency),
  8 GPU cores, 16 GB unified memory, idle host.
- Result: 351 frames/s end to end (0.251 s) against 78 frames/s before the
  change (1.124 s) — 4.5× — with an identical 2,104,841-byte output. The
  raster-only sweep at 1920×1080 went from 33 to 166 frames/s in the same run.

### Export through the render-ahead pipeline (2026-10-27)

- Workload: the ignored `a_render_ahead_export_writes_a_probeable_file` — a blank
  1920×1080, 30 fps, 3 s timeline (90 frames), no source media, so the row measures
  the export loop itself: GPU composite, readback, colour conversion, FFV1 encode,
  mux.
- Source/build: `or_app_bridge` the commit that pipelined the export loop, debug
  test profile.
- Codec/backend: FFV1 in Matroska, software encode, wgpu Metal for the composite.
- Machine: MacBook Air M5 (Mac17,3), 10 CPU cores, 8 GPU cores, 16 GB unified
  memory, idle host.
- Result: 21.6 frames/s (4.166 s) against 13.7 frames/s (6.569 s) for the
  frame-at-a-time loop — 1.58× — with both runs writing 947,529 bytes. The file
  probes as Matroska, `ffv1` 1920×1080 at 30 fps plus `pcm_s16le` 48 kHz stereo,
  duration 3.000 s on both streams.

This row has no source decode in it: a project with camera media will show a
smaller multiple, because decode adds work to the render side that pipelining
cannot overlap with itself.

### Media artifact pool width (2026-10-29)

- Workload: the ignored `artifact_throughput_by_pool_width` test —
  `crates/or_core/tests/artifact_throughput.rs` — generating one thumbnail and
  one waveform for each of eight 640×360, 1.5 s clips (16 artifacts), cold cache,
  at four pool widths.
- Source/build: `or_core` release test profile, system FFmpeg 8.x.
- Codec/backend: H.264/AAC sources, FFmpeg subprocess per artifact.
- Machine: MacBook Air M5 (Mac17,3), 10 CPU cores, 16 GB unified memory, idle
  host.
- Result: 34.4 ms per artifact at one worker, 15.3 ms at two (2.2×), 8.7 ms at
  four (1.8×), 5.9 ms at eight. Scaling stays close to linear because a job is
  one short-lived FFmpeg process, not a persisted thread.
- Decision: the app asks for four workers when the machine reports at least six
  parallel slots and two otherwise (`media_artifact_worker_count` in
  `crates/or_app_bridge/src/api/project.rs`), so a cold multi-clip import fills
  the library about twice as fast while four of ten cores remain for preview and
  playback.

These are measurements of one workload, not a budget row: they are not enforced
by `scripts/bench_quality.py` and must be re-measured before being quoted again.

### Measured import capability per host (2026-11-05)

- Workload: `scripts/probe_media_matrix.py` with 18 container/codec fixtures
  (MP4, MOV, MKV, WebM, WAV, MP3, M4A, OGG, PNG, JPEG, WebP, plus GIF and TIFF as
  expected refusals), generated by a general-purpose `ffmpeg` on `PATH` and then
  probed and decoded by the shipped build under test.
- Machines: MacBook Air M5 (Mac17,3) with the pinned FFmpeg 8.1.3 prefix; Debian
  13 virtual host, 20 vCPU/15 GB, system FFmpeg 7.1.5. Windows 11 was probed and
  has no FFmpeg installed, so no Windows row is recorded.
- Result: macOS accepts and decodes 15 of 18 fixtures; Debian accepts and decodes
  18 of 18. The three macOS misses are one host limitation and two by design:
  AV1 (`Your platform doesn't support hardware accelerated AV1 decoding`), GIF and
  TIFF (outside the import profile).
- The shipped macOS build has encoders for H.264, VP9, FFV1, FLAC and Opus only;
  it has no HEVC, ProRes, AV1 or MP3 encoder, which is why export keeps three
  profiles. Debian's distribution build has `libsvtav1`, `prores_ks`, `libx265`
  and `libmp3lame`; OR does not request them.
- Decision: import decodes one real video frame before admitting a file, so a
  codec the build lists but this machine cannot run is refused with
  `DECODE_UNAVAILABLE` and the codec plus reason, instead of a clip that fails at
  its first preview frame. The refusal is proven in the running app by
  `scripts/ui_scenarios/media-decode-refused.json`.
- Cost: one extra decode of the first frame per imported video. It runs inside the
  existing bounded import job, not on the UI thread.

### Where an exported frame's time actually goes (2026-10-27)

Instrumented on the same blank 1920×1080 export, per frame, after the render-ahead
change:

- render (decode, GPU composite, readback): 2.8–3.6 ms per frame.
- delivery encode (VP9, BGRA→YUV plus libvpx): 22–25 ms per frame, so a WebM
  export is encoder-bound, not render-bound.
- the first frame carries a one-off 2.5 s render-device initialisation. In the
  app this is paid by the first preview, not by an export started afterwards; in
  a fresh test process it dominates a short export.
- `or_render`'s own 640×360 row is 1.4 ms p50 including readback on the same
  Metal adapter, so the bridge adds little per frame.

### Viewer frame publish conversion (2026-10-30)

- Workload: `ViewerTextureAdapter::publish_rgba` on a 1920×1080 RGBA frame, the
  step every macOS viewer frame takes between the renderer and Flutter's texture
  upload. It is measured by the ignored bench test
  `viewer_publish_rgba_conversion_cost` in `crates/or_runtime/src/lib.rs`; run it
  with `cargo test -p or_runtime --lib viewer_publish_rgba_conversion_cost --
  --ignored --nocapture`, and add `--release` for the shipped profile.
- Machine: MacBook Air M5.
- Before: debug **59.0 ms p50 opaque / 59.3 ms translucent**, release 2.78 ms /
  2.16 ms. The loop appended four bytes per pixel and divided by 255 four times
  per pixel, which an unoptimised build does not fold into a multiply.
- Change: a destination buffer allocated at the exact size with chunked writes,
  the same `(value × alpha + 127) / 255` rounding expressed as the exact shift
  form `(x + (x >> 8) + 1) >> 8` (verified equal for every `x` up to 65 152), and
  an opaque fast path that only swaps red and blue, because video frames are
  opaque.
- After: debug **13.5 ms opaque (−77%), 23.8 ms translucent (−60%)**; release
  **2.01 ms (−28%), 1.91 ms (−12%)**. Release gains less because the optimiser
  already turned the constant division into a multiply, so the remaining win is
  the removed per-pixel append.
- The published bytes are unchanged: the opaque path skips a multiply by 255,
  which is the identity, and the mailbox tests pin the premultiplied values.
- What this change did not move: the `interaction-latency` scenario's
  `preview-frame-step-forward-and-back` row (p50 3.76 → 3.66 ms, p95 17.85 →
  19.59 ms, within run-to-run noise). That block steps frames on an empty
  project, so it exercises the transport and rebuild path, not a 1080p publish;
  its `RESULT: OR_UI=PASS` is the regression check, not the measurement.

### Assistant context publishing during playback (2026-10-30)

- Problem: `_onPreviewStateChanged` in `apps/or_app/lib/screens/editor_shell_preview_screen.dart`
  published an assistant context on every preview state, `AssistantController.setContext`
  notified its listeners unconditionally, and `AssistantPanel` rebuilds its whole
  transcript, status row and composer on every notification. Playback reports a
  playhead every frame, so a playing project with the rail open rebuilt the
  panel at frame rate even though the status row only shows hundredths of a
  second.
- Change: `AssistantEditorContext` compares by value, `setContext` drops a
  context the panel already has, a playhead-only move during playback publishes
  at most every `assistantPlayheadRefreshInterval` (250 ms), and a paused seek or
  a selection change still publishes at once. The selected clip's label is
  cached per clip id, so the per-tick path no longer rescans every clip page.
- Measured by `apps/or_app/test/assistant_context_test.dart`: 240 preview states
  of a four-second playback publish **16 contexts instead of 240** panel
  rebuilds, and the panel's status row still tracks the transport.
- Real app: `scripts/ui_scenarios/assistant-playhead.json` — the project is
  opened, a clip inserted, the assistant rail opened (`editor-tab-assistant`),
  and three frame steps must move the visible `Playhead 0.00 s` label, which
  they do immediately because a paused move is never throttled; the run ends on
  `Playhead 0.10 s`. `RESULT: OR_UI=PASS` on this Mac.
- What this does not change: the panel still rebuilds once per published context
  (four times a second while playing), and a settled conversation with no
  selection still shows the playhead row, which is why the row is published
  rather than removed.

### MotionScene preview stills (2026-10-27)

- Workload: a 24-line Rust code scene, one frame rasterised, then
  `encode_png`, at both the panel default and 1080p.
- Source/build: `or_render` the commit that moved PNG encoding onto the `png`
  crate, release profile.
- Machine: MacBook Air M5.
- Result: the hand-rolled stored-deflate writer produced 0.92 MB in 3.77 ms at
  640×360 and 8.3 MB in 34.4 ms at 1920×1080. Fast deflate through the bundled
  `png` crate produces 26 KB in 0.17 ms and 67 KB in 0.74 ms. A flat vector scene
  compresses exceptionally well; a scene carrying photographic image nodes will
  compress far less, and there the encode gets slower than a stored block in
  exchange for a smaller payload, which is the right trade for a still that
  crosses the bridge into the panel.

### Interaction latency after in-place preview refresh (2026-10-28)

- Workload: `scripts/ui_scenarios/interaction-latency.json` on the Flutter test
  binding — ten repeats per block, timed to the visible state rather than to the
  harness's settle.
- Result: preview frame step forward/back **p50 5.2 ms, p95 14.8 ms** (inside the
  16.68 ms budget); Projects/Home screen switch p50 101.7 ms, p95 179.1 ms;
  export dialog open/cancel p50 133.6 ms, p95 165.3 ms.
- Re-run 2026-10-29 after the shell and timeline extraction: frame step
  **p50 5.4 ms, p95 12.8 ms**; Projects/Home switch p50 138.5 ms, p95 171.2 ms —
  the same order as the 2026-10-28 row, so the refactors did not move this path.
- Caveat: debug-lane wall clock, not a release or GPU claim. The edit-to-preview
  path is structural evidence (one seek, texture kept) plus the widget contract,
  not a separate wall-clock row yet.
- Re-run 2026-11-14 on the M5 through the same harness, after this pass changed
  the preview refresh path and the inspector layout: frame step **p50 4.37 ms,
  p95 22.72 ms** (the p50 is inside the 16.68 ms budget; the p95 tail is a single
  slow repeat, not the steady state — the earlier rows show 14.8 and 12.8 ms on
  the same workload). Projects/Home switch p50 84.19 ms, p95 126.45 ms — **better**
  than both earlier rows. Export dialog open/cancel p50 116.68 ms, p95 231.1 ms;
  project open from recents 1 449.79 ms for a fixture project. The measurement that
  moved backwards is the export dialog's p95 (165.3 → 231.1 ms); it is a debug-lane
  wall clock on a machine also running a UI sweep, so it is recorded rather than
  acted on, and the p50 is the number to compare.
- **A correction, 2026-12-06**: the `project open from recents 1 449.79 ms` in the
  row above measured the harness, not the app. `measure` times the wall clock of
  the steps inside it, and `_settle()` is about 340 ms of pumps per action; the
  block's tap was the only one in the file without `"settle": false`. Split on
  this host: tap alone settling 1 606–1 691 ms, tap alone without settling
  7–10 ms, the shipped pair without settling **151.8–162.0 ms**. `export-encode`'s
  `export-end-to-end` moved from 3 179 ms to **760 ms** for the same reason, and
  `scripts/test_or_ui.py::test_no_measured_block_times_its_own_settle` now refuses
  the shape in any shipped scenario
  (`docs/evidence/2026-12-04/three-controls-that-reached-nothing.md` §59).

### A cached title costs no key (2026-11-14)

A text layer is identical for many consecutive frames, and the preview budget is
16.7 ms, so the cached path matters more than the drawing path. The cache lookup
used to build a `TextCacheKey` — a `String` plus a `Vec<(usize, usize, TextColor)>`
— on every layer of every frame merely to compare against the stored keys. The key
now compares against the entry in place (`TextCacheKey::matches`) and is only
built on a miss, where the insert needs it anyway.

The rasterizer's own counters are the check: eight cached calls at 320x180 leave
`rasterized` unchanged and advance `lookups` by eight, and a different title still
draws exactly once. Test:
`crates/or_render/src/text.rs` →
`a_cached_title_is_never_drawn_twice_and_a_miss_still_draws`.

## The device callback stopped allocating (2026-11-14)

- **Question.** A read-only review of the audio path found the realtime callback
  still reaching the allocator on every block: `LinearResampler::push` called
  `extend_from_slice`, and `render_block` resized the stereo scratch buffer before
  pulling. The existing allocation test
  (`crates/or_audio/tests/realtime.rs::device_callback_does_not_allocate`) only
  covered `AudioConsumer::render_into`, which is the mixer's own entry point, not
  the device callback that walks the resampler.
- **Why it matters.** The deadline on the Debian host is 21.33 ms against a ~30 µs
  callback, so the margin is enormous and this was never going to drop a buffer by
  itself. The mechanism is what justifies the change: an allocation can take a lock
  the mixer's owner holds, and a lock wait on the audio thread is a missed deadline
  by construction, not by probability.
- **Change.** `CallbackState::new` reserves the resampler queue for
  `MAX_CALLBACK_FRAMES + MAX_CALLBACK_FRAMES/2 + 2` and allocates the stereo scratch
  at full size once; `render_block` clears and slices into what is already there,
  and only resizes if a driver asks for more than the reserved block (it cannot:
  the reservation is the largest block the code accepts).
- **Verification.** `crates/or_audio/src/device.rs::a_full_size_callback_block_allocates_nothing`
  counts allocations through a thread-local counting allocator at 48 kHz and
  44.1 kHz for blocks of 256, 1 024, 4 096 and `MAX_CALLBACK_FRAMES`, with the
  test's own buffers allocated *before* the counter is read. **Proven red** by
  disabling the reservation: `"push of 256 frames at 48000 Hz allocated"`. A second
  test, `the_resampler_queue_is_reserved_for_a_full_block`, pins the capacity so a
  future shrink of the reservation is caught rather than silently re-allocating.
- **Caveat.** This proves the *path* allocates nothing for a block it plans for; it
  does not prove a pathological driver configuration cannot ask for more. That case
  resizes once and then stops allocating, which is the correct failure shape for a
  realtime thread.

## Per-layer compositor cost, measured before changing it (2026-11-14)

- **Question.** A read-only review called the compositor's per-layer 64-byte
  uniform buffer and its bind group a per-frame waste (one buffer creation and
  one bind-group validation per layer per frame). The fix it proposed — one
  device-sized uniform buffer with `queue.write_buffer` and dynamic offsets —
  is real work on the frame path, so it needed a measurement first.
- **Workload.** `cargo test -p or_render --test compose_stage_cost -- --ignored
  --nocapture` on the M5, which composites the same 1920x1080 stack at 1 and 4
  layers and reports the median of 20 runs after 3 warmups.
- **Result.** one layer **1.98 ms**, four layers **4.53 ms**: 2.55 ms for three
  extra layers, i.e. **0.85 ms per extra layer** of NV12 upload + draw + bind
  group. The one-layer and two-layer rows agree (1.98 → 2.45 ms). The uniform
  creation is a rounding error inside that: 64 identical 64-byte creations cost
  less than a millisecond together.
- **Verdict.** Not the bottleneck, so it is **not** changed. Skipping work that
  a measurement says is invisible is the same rule as fixing what it says is
  not. The row is committed so a future frame-path change can re-take it.
- **Caveat.** `composite_layers_nv12` includes the GPU readback, so this is a
  bound on the frame's cost rather than a profile of the draw alone.

### Media preview repaint scope (2026-10-29)

- Workload: the widget test `a preview for media that is not on the timeline
  repaints only the media pane` (six library-only items, three thumbnails
  finishing after a baseline).
- Result: the media pane repainted for every finished thumbnail while the
  timeline panel build count stayed flat, so library-only previews no longer
  rebuild the editor. Media used by a clip still repaints through the shell.
- Caveat: widget-test build instrumentation, not frame timing; it bounds the
  rebuild scope, not the paint cost.

### Hardware export from GPU NV12 planes (2026-10-27)

- Workload: the ignored `a_hardware_export_writes_from_gpu_nv12_planes` — a blank
  1920×1080, 30 fps, 4 s timeline (120 frames) exported to the MP4/H.264 profile,
  run three times per path on the same host.
- Source/build: `or_app_bridge` the commit that moved the colour conversion to
  the GPU, debug test profile.
- Codec/backend: VideoToolbox H.264, wgpu Metal composite and conversion.
- Machine: MacBook Air M5, 10 CPU cores, 8 GPU cores, idle-ish host.
- Result: GPU NV12 planes 1.868 s against packed RGBA plus swscale 4.447 s — 2.4×.
  The decoded picture of a blank frame is luma 16, chroma 128, i.e. limited-range
  black, and the container probes as `h264` 1920×1080, `color_range=tv`,
  `color_space=bt709`.

The saving is larger than the 2.02 ms swscale step alone because the packed path
also wrote an 8.3 MB RGBA frame back, swizzled it to BGRA and copied it into an
FFmpeg frame: 3.1 MB of planes replaces all of that.

### Delivery quality preference (2026-10-27)

- Workload: the ignored `a_delivery_export_honours_the_quality_preference` — a
  blank 640×360, 30 fps, 2 s timeline exported twice to WebM, once per quality.
- Source/build: `or_app_bridge` the commit that added the preference, debug test
  profile, software VP9.
- Machine: MacBook Air M5, idle host.
- Result: `speed` wrote 3,680 bytes and `quality` wrote 3,764 bytes. A blank
  frame is the hardest case for a rate-control difference; the earlier 1080p clip
  measurement (`good`/`cpu-used 4`/`crf 32` against `realtime`/`8`/`36`) was
  SSIM 0.9811 against 0.9778 at 8.81 MB against 8.40 MB, for 4.6× the encoding
  time. On a delivery export the render side is the slower half at 1080p, so most
  of that encoding time is hidden.

### Measured dead ends (2026-10-27)

Five candidates were measured on the same host and refused. They are recorded in
one place so the next attempt does not repeat the work:
[performance/rejected-experiments.md](performance/rejected-experiments.md#measured-dead-ends-2026-10-27).
One of them — the assembly finding — was superseded by the 2026-11-11 measurement
that made `--disable-asm` a 2.8x cost on the writer's conversion, and closed on
2026-11-12 when the flag came off every recipe (1.59x on the WebM writer row,
2.28x on decode, first-party on macOS arm64).

## Seam sizes (2026-10-30, round 188)

Tracked so a future round can tell whether a seam grew back:

| owner | lines |
| --- | --- |
| `apps/or_app/lib/shell/app_shell.dart` | 5051 |
| `apps/or_app/lib/screens/editor_timeline_panel.dart` | 4217 |
| `apps/or_app/lib/screens/editor_shell_preview_screen.dart` | 2277 |
| `apps/or_app/lib/screens/editor_inspector_panel.dart` | 1446 |
| `crates/or_app_bridge/src/api/project.rs` | 3083 |
| `crates/or_app_bridge/src/api/timeline.rs` | 835 |
| `crates/or_app_bridge/src/api/project_clip_settings.rs` | 402 |
| `crates/or_app_bridge/src/api/project_preview.rs` | 148 |
## Session-scoped invariants

`MediaPreviewQueue` and `MediaArtifactMailbox` belong to one project session:
both reset on every session swap (open, close, reopen), and
`_requestMediaPreview`'s `finally` only settles the submission counter when the
session is still identical. Any new owner of a session-scoped listener must be
reset in the same two sites, or the counter and the early-event map leak across
projects.

## Job slots fade with their job

`ExportFlow.isActive` is false once the flow has given up polling
(`_failed`), even though the client never saw a terminal job state: otherwise a
dead job keeps Export disabled and makes closing the project wait for work that
will never finish (round 137). The polling budget is also per job — `start()`
resets it. The same rule applies to any future job host: a superseded or
abandoned attempt releases the slot it claimed.

## macOS keychain bridge

`NarrationBridge` runs every keychain route (`get`, `has`, `set`, `delete`) on a
global queue and replies on the main thread: `SecItemCopyMatching` blocks the
caller while macOS asks for keychain access, and running it on the platform
thread froze the whole app when the prompt was never answered (traced with
`sample` on the hung process). The Dart side bounds each call to ten seconds and
fails with `KEYCHAIN_TIMEOUT`, so an unanswered prompt reads as a check that is
still pending instead of a frozen window.

A refresh that loses a generation race **returns without touching state**: the
newer refresh owns the page, tracks and error. Clearing them (or reporting the
race) emptied the library or flashed an empty timeline, which rounds 106, 111
and 112 removed.

## Harness environment gaps

- The app launched by `flutter build macos` + the harness lists **no installed
  `say` voices** ("No installed voice was found."), even though
  `VoiceoverService().listVoices()` returns `Linh (vi_VN)` under `flutter test`
  on this machine. The dialog now explains how to add a voice, but the harness
  app's inability to run `say` needs its own round. Round 121 ruled out two
  causes: the voice service now calls `/usr/bin/say` absolutely (GUI apps get a
  minimal PATH), and the harness build carries no `app-sandbox` entitlement —
  neither changed the result. Next hypotheses: the app's locale/environment
  makes `say -v ?` print a different table, or speech synthesis is gated by
  TCC in that launch context. `scripts/ui_scenarios/production-voice-music.json`
  stays voice-dependent until then. The service now throws ("say printed N
  rows") instead of returning an empty catalog, and the dialog shows the
  empty-state text; a diagnostic scenario that waits for that error text is the
  next cheap probe of the harness app's `say` output.

## Harness isolation

The integration harness launches the real app against the **user's** support
directory, so narration settings persist across runs: after a round that left
`provider: local`, `production-voice-music` opened on the local provider and
its `Linh (vi_VN)` wait timed out. Scenarios that assume a default provider must
select it explicitly (`voiceover-provider-system`). A tree captured right
after a tap also raced the build; the runner now settles before `tree`.

## Local speech server stand-in (2026-10-30)

The local narration path can be exercised without the real clone server: preset
the saved narration settings to a fake HTTP server on a spare port that answers
`/health`, `GET /v1/voices` and `/v1/audio/speech`, and give the settings a
`local_voice_id` plus a `local_reference_path` (the harness may then open with
the local provider already connected). A fake that answers `404 Voice not found`
stands in for a server that restarted and forgot its enrolment.

Two directions were verified this way on the harness app, with the settings file
restored afterwards:

- `local_clone_acknowledged: false` produced the "tick the rights
  acknowledgement" guidance, **zero** `POST /v1/voices` requests and the settings
  file still `false` — the run refused to re-clone.
- The acknowledgement on record produced exactly one enrolment POST and then a
  successful retried line ("Added 1 narration"), so the recovery still works when
  consent is there.
- Pressing **Preview** with the acknowledgement off reached the same guidance and
  sent no enrolment; with it on, the fake server logged the failed speech, one
  `POST /v1/voices` and a second successful speech, and the dialog showed no
  error — Preview and Generate take one recovery path.
- A fake that refuses a part whose declared `Content-Type` does not match the
  clip's filename (the format-trusting behaviour real servers have) logged
  `ENROLL-ATTEMPT filename=reference.mp3 declared=audio/wav` and refused before
  the change, and `declared=audio/mpeg` with a successful retried speech after
  it. The reference was an MP3 encoded from `scripts/ui_scenarios/vi16.wav`.

The scenario `scripts/ui_scenarios/voiceover-local.json` is committed, and the
stand-in it needs is `scripts/fake_local_tts.py` (see
`docs/operations/ui-harness.md`); the throwaway variations above — a fake
that refuses a mismatched declared type, a settings file preset to a spare
port — were scratch work and are not.

## Verification ideas not yet built
- The inspector's validation line (`inspector-error`, a live region) is still not
  asserted end to end: its rule now lives in `inspector_audio_validation.dart`
  and is unit-tested there (5 cases), but reaching the line through the real
  dialog needs a field whose formatter stops rejecting the keystroke first. The
  formatter question itself is open (accept out-of-range and let Apply speak,
  or label the clamp).


- A generation-gated fake (`summaryGate`, `mediaPageGate`) can pin the
  superseded-refresh branches behind a stale `listMediaPage`/`getProject` reply,
  which is the only way to assert the round 112 rule ("a losing refresh touches
  no state") end to end.

### Interaction, frame and playback budget on the local M5 (2026-11-01)

- Workload: `scripts/ui_scenarios/editor-frames.json`,
  `scripts/ui_scenarios/playback-pacing.json` and
  `scripts/ui_scenarios/interaction-latency.json` through the semantic harness on
  the Flutter test binding; 1440×900 editor, 1280×800 latency probe, 720p30
  H.264/AAC fixture.
- Source/build: this checkout after the viewer-zoom and packaged-speech changes,
  debug lane. Machine: MacBook Air M5 (Mac17,3), 10 CPU cores, 16 GB unified
  memory, idle host.
- Editor frames: open 89 frames at 29.47 fps, build p50 0.55 / p95 0.64 ms, span
  p95 0.94 ms; Audio panel p95 0.68 ms / 0.91 ms; Text panel p95 0.65 / 0.95 ms.
  All are well inside the 4 ms build and 8 ms span budgets.
- Playback: 151 frames over 5.02 s (29.78 fps), build p95 0.70 ms, span p95
  0.95 ms, vsync gap p95 33.36 ms, worst gap 50.04 ms.
- Interaction latency, two runs: screen switch p50 67–83 / p95 123–128 ms;
  preview frame step p50 3.1–4.0 / p95 7.4–23.1 ms; export dialog open+cancel
  p50 100–133 / p95 130–135 ms; opening a recent project 1434–1504 ms.
- Debt: the 23.1 ms frame-step p95 was a single-run outlier and did not reproduce
  (7.4 ms next run), so the tail needs a longer repeated measurement before it is
  called a regression. Screen and export-dialog latency are user-visible but
  below 200 ms; the ~1.5 s recent-project open is the largest single wait
  measured.
- Limits: the harness runs the Flutter test binding, so this is a software-path
  relative signal, not a GPU/compositor claim; release pacing was not recorded in
  this run.

## Known gaps

### Session 2 (2026-11-09) — what is now measured, and what is still open

Measured this increment, with evidence under
[docs/evidence/2026-11-09/](../evidence/2026-11-09/README.md):

- **Every claim travels with a host.** Companion-tool provenance, the MCP live
  handshake and five GUI journeys pass on macOS, Debian and Windows; the Windows
  runs happened in the console session (`schtasks /IT`), which is the only
  desktop that host has. A journey that has not been re-run on a host is not a
  claim about that host.
- **Throughput is attributed, not just totalled.** Full-pipeline, render-only,
  decode-only and encode-only rows exist for 1080p and 4K at both output sizes
  on all three hosts, so a regression names its stage. The 4K→1080p penalty is
  FFmpeg's scaler inside the decoder (10.0 ms macOS, 12.6 ms Debian, 18.6 ms
  Windows per frame); decoding native and scaling later would remove it, and
  that is recorded as a recommendation rather than implemented, because it
  changes the visual path and needs a frame-level comparison first.
- **A machine without a usable GPU still renders.** Forcing Debian's Vulkan
  enumerations to lavapipe, then to nouveau-with-no-card, then to real Vulkan
  produced three successful exports with identical output size (198.6, 197.9 and
  197.8 fps on the 60-frame 1080p row), falling back to the OpenGL backend
  instead of failing.

Still open, stated as limits rather than as work in progress:

- **Flatpak sandbox runtime is BLOCKED on this lab.** The package builds,
  installs and reports its version and permissions, but `bwrap` cannot create
  namespaces inside this Debian container (`CapEff: 0000000000000000`), so the
  installed app has never been run inside the sandbox. A host that can run
  `bwrap` is the missing condition.
- **NVIDIA and AMD rates are UNVERIFIED.** No such device exists on the three
  hosts. Detection, adapter reporting, the no-device fallback and the encoder
  ladder are tested; the numbers are not.
- **The packaged-app surface is thinner than the debug lane.** Journeys run
  against the debug harness; the packaged bundle is covered by install, launch,
  `or version`, `or tools list` and an export, not by the full journey set.
- **A phone-width timeline lane is 48 px and that is a measured limit, not a
  guess.** At 320 px wide the compact layout's 4:2 split and the fixed 272 px
  track header leave the lanes 48 px, so a five-second compound clip measures
  `272,261 48x48`: its length is unreadable and a `secondary_tap` on it opens no
  context menu, which makes the sequence drill-in reachable only through the
  Inspector sheet. Two fixes were measured on 2026-12-09 and reverted, each for a
  better-established reason rather than for effort: giving the timeline two
  thirds whenever two sixths would be under 140 px broke `preview-next-frame` at
  320x440 (`short compact viewer does not overflow once frames exist`,
  `apps/or_app/test/widget_test.dart:12704` — a viewer without its transport
  cannot step a frame), and narrowing the header overflowed its own `Row` at a
  200 % text setting at 160 px (54 px over), 216 px (14) and 244 px (18) across
  three widget lanes. The lane scrolls, which is why the limit is tolerable rather
  than a defect to fix blind
  (`docs/evidence/2026-12-04/three-controls-that-reached-nothing.md` §158).


0. Harness wall clock is not app latency. A temporary in-app stopwatch around
   `_openProjectLocation`/`_startProject` (file sink, one `reopen-twice` run on
   2026-10-29) read **recovery 4 ms, `openProject` 9-11 ms, summary+first
   media/timeline fetch 11-62 ms**, while the harness block timed the same
   `tap recent -> empty timeline` at **1454 ms**. The difference is the debug
   test binding: semantics lookups, `pump` loops and `wait` polling. Quote the
   harness numbers as a relative regression signal, never as user latency, and
   use in-app timers before claiming an open-path cost. Write those timers to a
   sandbox-writable sink (`path_provider` temp), not `/tmp`: the packaged app is
   sandboxed and a `/tmp` write fails silently, which looked like 'no timings'
   until the sink moved (round 157). The follow-up also showed the timer must
   sit in the *paging* function (`_refreshMediaPage`), not in a helper such as
   `_findMaterializedMedia` that only runs on one path — a timer in the wrong
   function produces "no numbers", which reads exactly like "no cost". With the
   probe finally in `_refreshMediaPage`, the page fetch is **0-6 ms** in app
   (17 calls over `editor-journey`: 0 ms once warm, 5-6 ms cold, library
   of 0-1 items). Paging is not a bottleneck; the harness-inflated numbers are
   a test-binding artifact, not UI cost. The export path now has its own
   end-to-end row (`export-encode`): dialog + real encode of the 1 s fixture
   measured 2933 ms (n=1, debug lane) through to `Export complete`, so a
   regression in the export lane finally has a scenario that fails.

0. `assistant-motion` is flaky on a cold run: once it aborted right after
   `assistant-send` (no step line for the following tree, no crash report, and
   `assistant-edit` passed in the same batch), then passed on an immediate
   rerun. Treat a first-failure as inconclusive, rerun once, and only then
   investigate — the assistant lane depends on an external harness spawn that
   is not part of the app. A second
   row (`export-long`, 5 s 720p30 fixture) measured **3083 ms for 150 frames
   (~49 fps)** end to end including the dialog and probe: h264+aac, 5.013 s,
   2.6 MB. Encoding, not decoding (903-1151 fps), is the throughput owner.
   Feeding swscale RGBA instead of swapping channels per pixel measured 3079 ms
   (no change), so the cost is compositing/VideoToolbox, not the frame copy —
   don't optimise that loop again on a hunch. The real lever is in
   `crates/or_app_bridge/src/preview.rs`: the direct single-clip path always
   returns packed RGBA even when the export asked for NV12, so each frame pays a
   CPU YUV->NV12 swscale. That is still cheaper than the alternative: routing
   NV12 exports through the GPU composite path (skipping the direct shortcut)
   measured **3477 ms** against 3078 ms, so the direct path stays and the CPU
   conversion is the cheaper branch for a single full-size clip.

0. The media page-two failure path is covered by a widget test
   (`widget_test.dart`, "a failed media page offers a retry that reloads it"):
   it drags the keyed `media-list` until `media-load-more` is built, fails the
   second page, asserts the footer error, then retries and asserts the error is
   cleared. A retry also puts the panel into its loading state before the
   summary is awaited (the error footer is replaced by the loading indicator),
   and "the media error retry shows a reload state" pins that: it holds the
   summary with `summaryGate`, taps retry, asserts the retry is gone and a
   progress indicator is shown, then completes the gate and asserts the error
   cleared.

1. Pacing has engine frame timings and now fails a scenario when a `frames`
   step crosses its `max_build_p95_ms` / `max_span_p95_ms` budget
   (`scripts/ui_scenarios/editor-frames.json`), but it still runs under the
   Flutter test binding: no presented-frame (vsync/compositor) budget and no
   measurement of a GPU-composited window.
2. Hardware encode exists for the MP4 profile and its colour conversion runs on
   the GPU (ADR 0011); hardware decode, shared GPU surfaces, a hardware path for
   VP9 and Android audio are not implemented.
3. Native/packaged claims for Windows, Linux and Android remain hosted-CI
   authority; a local result never becomes acceptance for them.
4. Representative camera-media compatibility, large libraries and
   physical-device performance are unproven.
5. Clean-machine install/upgrade/uninstall is unverified.
6. The largest sources are still single files — `apps/or_app/lib/shell/app_shell.dart`
   (9 674 lines, up from the 5 051 it had when its recovery decisions and dialogs moved to
   `apps/or_app/lib/shell/project_recovery.dart` and
   `apps/or_app/lib/shell/project_recovery_dialogs.dart`) and
   `apps/or_app/lib/screens/editor_shell_preview_screen.dart`, and
   `crates/or_app_bridge/src/api/project.rs` still holds the opaque handle and most
   bridge methods after its view types moved to `crates/or_app_bridge/src/api/views.rs`
   (re-exported so the generated bridge keeps the same paths) and the media artifact
   requests moved to `crates/or_app_bridge/src/api/project_artifacts.rs`, the
   transcription surface to `crates/or_app_bridge/src/api/project_transcription.rs`
   and media import/relink/removal to `crates/or_app_bridge/src/api/project_media.rs`, and
   the timeline structure commands (tracks, clips, text clips, markers) to
   `crates/or_app_bridge/src/api/timeline.rs`, the preview transport and
   preparation calls to `crates/or_app_bridge/src/api/project_preview.rs`, and
   the clip settings commands (visual, audio, speed, reverse, freeze) to
   `crates/or_app_bridge/src/api/project_clip_settings.rs` — and the
   `or timeline` verb's 48 helpers (4 831 lines, `run_timeline` alone 3 414) moved
   out of `crates/or_cli/src/commands.rs` into
   `crates/or_cli/src/commands/timeline.rs`, and then the 37 items reached only
   from `run_motion` into `crates/or_cli/src/commands/motion.rs` (2 224 lines) —
   MOVEs resolved from the call graph (every item there is reached from that one
   verb and from nothing else), which is why the parent still holds the other
   fourteen nouns at 7 595 lines — and
   `crates/or_core/src/application` is a
   module whose `mod.rs` still carries request dispatch and the command catalog,
   while the suite is split into `crates/or_core/src/application/tests/` with one
   module per owner file. Extraction follows feature ownership, not line counts: `apps/or_app/lib/shell/platform_menus.dart`
   holds the macOS menu bar, `apps/or_app/lib/motion/motion_insert_log.dart` the
   motion insert record, `apps/or_app/lib/screens/editor_tool_actions.dart` the tool
   panel copy and action lists, `apps/or_app/lib/screens/editor_media_library.dart`
   the media library pane (items and empty/filter/error states), and
   `apps/or_app/lib/screens/editor_media_preview.dart` one item's preview states
   (pending, ready, failed-with-retry),
   `apps/or_app/lib/screens/editor_panel_header.dart` the shared tool-panel title
   row, `apps/or_app/lib/screens/editor_inspector_panel.dart` the clip and sequence
   inspector, `apps/or_app/lib/screens/editor_viewer_panel.dart` the preview,
   transport and scrub state, `apps/or_app/lib/screens/editor_frame_rate.dart` the
   shared sequence rate menu, `apps/or_app/lib/screens/editor_labels.dart` the time,
   speed and shortcut labels, `apps/or_app/lib/screens/editor_rational_time.dart`
   the seconds → canonical time conversion,
   `apps/or_app/lib/screens/editor_timeline_panel.dart` the timeline panel, its
   pointer/scrub gestures and clip context menu,
   `apps/or_app/lib/screens/editor_timeline_actions.dart` the clip context menu
   contents, the marker rename/delete flows and the actions dialog,
   `apps/or_app/lib/screens/editor_timeline_dialogs.dart` the trim, split, slip,
   boundary, move, speed and delete dialogs plus the text-clip editor,
   `apps/or_app/lib/screens/editor_timeline_shared.dart` the track labels, exact
   rational comparison and unit field the panel and its dialogs share,
   `apps/or_app/lib/screens/editor_timeline_painters.dart` the ruler, grid and
   placeholder painting,
   `apps/or_app/lib/screens/editor_media_preview.dart` the media library preview
   surface with its failed-state retry,
   and
   `apps/or_app/lib/production/audio_tool_flows.dart` the voiceover, recording and
   music workflows, `apps/or_app/lib/shell/export_flow.dart` the export job, its
   polling timer, the chosen destination and publishing the finished file,
   `apps/or_app/lib/production/media_import_flow.dart` the per-file import walk,
   its progress label and the closing batch statement,
   `apps/or_app/lib/shell/caption_import_dialog.dart` the caption-file review
   dialog (blank-skip, byte limit, explicit accept),
   `crates/or_core/src/application/types.rs` the command and
   query descriptors, envelopes, change sets, result records and error types,
   `crates/or_core/src/application/timeline.rs` the timeline track, clip and
   marker commands with their staging helpers, `crates/or_core/src/application/queries.rs`
   the read queries, `crates/or_core/src/application/media.rs` the media add,
   remove and relink commands, and `crates/or_core/src/application/history.rs`
   the undo and redo command, and `crates/or_core/src/application/tests/` one
   module per owner file over a shared support module, and
   `apps/or_app/lib/production/media_preview_kinds.dart` the preview kind and
   artifact-event vocabulary, `apps/or_app/lib/shell/speech_model_messages.dart`
   the speech-model failure explanations,
   `crates/or_app_bridge/src/api/views.rs` the bridge view types,
   `crates/or_app_bridge/src/api/project_artifacts.rs` artifact requests, early
   events and subscriptions, `crates/or_app_bridge/src/api/project_media.rs` the
   import walk, relink and removal, `crates/or_app_bridge/src/api/project_transcription.rs`
   the transcription model and job calls, and
   `crates/or_app_bridge/src/api/media_artifact_config.rs` the artifact cache
   location, worker-pool sizing and service construction. Next seams, in order:
   the project lifecycle and the media preview request path in `app_shell.dart` —
   its recovery slice has started: the inspection-to-question decision, the
   choice-to-mutation mapping and the notice-combining rule are pure functions
   in `apps/or_app/lib/shell/project_recovery.dart`, and the checkpoint dialogs
   live in `apps/or_app/lib/shell/project_recovery_dialogs.dart`, while the
   shell keeps the gateway calls and the create/open/leave order;
   bookkeeping moved to `apps/or_app/lib/production/media_artifact_mailbox.dart`,
   the publish choice to `media_preview_publisher.dart`, the artifact read to
   `media_preview_reader.dart`, the queue/drain rules to
   `media_preview_queue.dart`, the page-pruning and retry policy to
   `media_preview_plan.dart` (pure `planMediaPreviews` and `retryablePreview`),
   and the selection guard to `timeline_project_identity.dart`; the
   request/dispatch pair stays where it is on purpose — it binds the gateway,
   the event subscription, the mailbox, the session identity and the shell's
   setState together, so an extraction would trade one coupling for ten hooks
   into the same object, and the pair is already covered by shell tests. Next
   seams: the project lifecycle, then the export bridge methods in
   `crates/or_app_bridge/src/api/project.rs` (they interleave with the export
   job), then the remaining dispatch catalog in
   `crates/or_core/src/application/mod.rs`. The timeline structure commands
   left `project.rs` for `crates/or_app_bridge/src/api/timeline.rs`, the
   preview transport for `crates/or_app_bridge/src/api/project_preview.rs`
   and the clip settings commands for
   `crates/or_app_bridge/src/api/project_clip_settings.rs`, each sharing the
   identity, revision and dispatch helpers through `pub(crate)` plumbing. The split may not change behaviour and lands under the
   existing tests.

## Evidence rules

- `scripts/check-repo.sh` is the source gate; `scripts/acceptance.sh` adds the
  documented Rust and Flutter lanes.
- A skipped, missing or unavailable check is `UNVERIFIED`, never PASS.
- Hosted CI is the only authority for native, packaged and cross-platform claims.
- Interface behaviour and interaction performance are part of the bar, not extras.

## Related

- [testing.md](testing.md)
- [operations/verification.md](../operations/verification.md)

## An adjustment layer's shape is decided by a measurement (2026-11-16)

An adjustment layer has no picture: it grades everything composited below it. Two
shapes can implement that, and `crates/or_render/tests/adjustment_cost.rs` measured
both at 1920×1080 on M5/Metal (median of 20 runs after 3 warm-ups, two RGBA layers):

| shape | total | surcharge per adjustment layer per frame |
|---|---|---|
| composite only | 3.98 ms | — |
| backdrop through the CPU (readback → grade → re-upload) | 35.18 ms | **+31.20 ms** |
| backdrop on the GPU (a second compose) | 3.98 ms | **≈ +4 ms** |

**Those rows were a debug build's, and the conclusion drawn from them was wrong.**
Re-measured in release, three runs each:

| measurement | debug | release |
|---|---|---|
| a no-op grade over a standing 1080p buffer | 25.50 ms | **0.21 / 0.24 / 0.25 ms** |
| composite of the stack | 3.59–5.27 ms | 3.57–5.57 ms |
| CPU backdrop | 33.5–35.2 ms | **7.04 / 7.04 / 8.04 ms** |
| surcharge per adjustment layer per frame | 28–32 ms | **3.13 / 3.13 / 4.47 ms** |
| an extra GPU compose of the same stack | 3.59–5.27 ms | 3.57–5.57 ms |

The 100× gap is the grade: per-pixel `Vec<u8>` loops over 2 073 600 pixels are
exactly what a debug build does not optimise, while the composite is GPU work and
unaffected. In release the two shapes cost **the same**, so **the CPU shape is
chosen**: its grading arithmetic already exists and is already covered by lanes,
where a WGSL version would reimplement twelve effects, four curves, three colour
wheels and a lookup table and could drift from the CPU one in a way only an export
would reveal. Same cost, more code, new divergence surface.

The rule this costs: **a performance decision that turns on a millisecond must be
taken in `--release`, and the lane must print the profile it ran in.** This is the
second time a debug number reached a decision in this mission.

Recorded rather than asserted in the lane: a threshold would be a number chosen to
fit whichever machine answered.

## The same lane, in release: the CPU effect rows were a debug build's (2026-11-16)

`crates/or_render/tests/compose_stage_cost.rs` was run in `--release` after the
adjustment-layer measurement turned out to be a debug artefact. The GPU rows barely
moved; **every row that measures CPU effect arithmetic fell by one to two orders of
magnitude**:

| Row | debug median | release median |
|---|---|---|
| `effect_none` | 25.65 | **0.34** |
| `effect_brightness` | — | 1.66 |
| `effect_contrast` | — | 1.85 |
| `effect_saturation` | — | 2.06 |
| `effect_blur_8px` | — | 16.23 |
| `effect_blur_64px` | — | 20.74 |
| `effect_blur_128px` | — | 22.00 |
| `effect_all_four` | 28.8 (saturation) | 28.82 |

The GPU rows are stable (empty scene 1.69 vs 1.64; one video layer 2.03 vs 2.01;
blended text 4.42 vs 4.42). So the conclusion those rows supported — "the effect
stack's plain colour effects are cheap, blur is not" — gets **stronger**, and its
figures were wrong by 25× for a no-op frame.

The blur figures are the interesting ones and they are **not** a debug artefact:
16–22 ms for an 8–128 px gaussian at 1080p survives into release, because it is a
separable box blur over 2 073 600 pixels per axis in scalar Rust. That is the real
remaining CPU cost in the compositor, and it is now a measured number rather than an
impression.

## A compositing decision has a measured price (2026-11-15)

`crates/or_render/tests/compose_stage_cost.rs` gained three rows beside the
existing ones, so a blend mode, a mask and a chroma key are compared on the frame
they actually cost rather than described. 1920×1080 NV12 composite, one video
layer plus one RGBA text layer, median of 20 runs after 3 warmups, M5/Metal:

| Row | median ms | Δ vs uncached |
|---|---|---|
| `video_plus_cached_text` | 1.987 | −0.69 |
| `video_plus_uncached_text` | 2.679 | — |
| `video_plus_keyed_text` | 2.775 | +0.10 |
| `video_plus_masked_text` | 3.069 | +0.39 |
| `video_plus_blended_text` | 4.339 | +1.66 |

The key is a branch inside a pass that already runs. The mask evaluates shape
geometry per fragment. The blend ends the pass, copies the accumulated frame and
starts a second pass with hardware blending off, which is why it is the only row
that pays a full-frame copy. An all-`Normal` stack never enters that path, so
existing projects are unaffected.

## A windowed decode is now a faithful decode (2026-11-15)

Two defects in the audio decode path, both found by comparing the cached and
streaming mixers on the 542-clip production rather than by a unit test:

- `SoftwareMediaDecoder::decode_audio` primed a seek with the container's
  declared priming alone. The AAC track of an MP4 declares `initial_padding` 0,
  so a window decoded on its own began on the wrong waveform. Priming with two
  codec frames fixed it: a 1600-frame window decoded alone drifted from a
  continuous decode by **1.16e-1** before and **1.97e-5** after (one 16-bit LSB
  is 3.05e-5).
- `clip_audio` trimmed a window to its range by rounding the start up and the
  end down, discarding the sample that straddles each boundary — the very
  sample covering the range's first and last output frame. Floor at the start
  and ceil at the end.

Measured on one AAC clip exported as FFV1+PCM and compared against ffmpeg's own
decode of the source (82 286 samples):

| path | exact | worst error | mean error |
|---|---|---|---|
| streaming, before | 28 995 | 3 873 | 232.7 |
| streaming, after | 43 414 | 4 | 0.47 |
| cached, before | 43 285 | 3 143 | 3.9 |
| cached, after | 43 444 | 1 | 0.47 |

On the full 317 s production, samples differing by more than 100 LSB between
the two paths fell from **17 397 to 69**, and stream-only silent frames from
**2 455 to 0**. The 69 that remain are all under a 44.1 kHz music bed and are
the resampler's sub-sample phase, measured at −52 dBFS — recorded as a
classified limit, not tolerated silently.

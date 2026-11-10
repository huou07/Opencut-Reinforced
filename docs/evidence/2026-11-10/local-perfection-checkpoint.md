# Local perfection pass — checkpoint 2026-11-10 (second session)

Continues `docs/evidence/2026-11-10/local-perfection-handover.md`. Base revision
of this session: `f91e2276615fda89ceab23e5e2a0e6b71580b712` on `main`, verified on
macOS, Debian (`~/or-mission`) and Windows (`C:\Users\hp\src\or-mission`) before
any measurement. Everything here is **local only**: no push, no tag, no PR, no
release. `origin/main` still points at `50d20202bf`.

## What this session did

The handover's open item 1 was "the render call, not the encoders": instrument
`or_render` and find out what the unnamed time inside `render_with_size` is.
That is done, and it produced one shipped optimisation, three retractions and a
measurement harness that was quietly inflating every short row.

**Instrumentation** (`crates/or_render/src/trace.rs`, off unless
`OR_RENDER_TRACE=1`): counters, percentiles (mean/median/p90/p95/p99/max),
histograms, and the twelve slowest frames with each stage's offset and duration.
Placed around readback allocation/submit/wait/repack, NV12 conversion, layer
upload and draw, target checkout, active-layer and caption scans, text
rasterisation, the renderer's first call, and every render-loop and writer-loop
iteration including the drop after a frame is written. `ExportStageTrace` also
prints `p99` and `max` now. Nothing prints per frame; the report is one block at
the end of an export.

**Shipped: a packed RGB source no longer detours through NV12.**
`render_with_size` decoded any canvas-covering clip to NV12 whatever the target,
so a WebM/FFV1/preview frame paid a BGRA→NV12 swscale pass (~10 ms at 1080p) for
the compositor to convert straight back to RGB, and the "lossless" FFV1 profile
subsampled chroma it never had. The choice now follows the export target *and*
the source format, with the source's `pixel_format` read from the project's own
media metadata (`bgra` for all 34 video assets here) into a `packed_rgb` flag on
`VideoClip`. NV12 exports keep planes; packed exports decode RGBA from RGB
sources; YUV sources keep the plane path.

Measured on the real project, 600 frames, same binary, release, back-to-back
(full tables in `docs/reference/export-performance.md`):

- FFV1 15.262 → 9.349 s and 16.199 → 11.011 s (1.47–1.63×), file 33.3 MB → 28.6 MB.
- WebM 28.073 → 23.881 s, repeat 23.301 → 23.454 s (writer-bound at VP9 34–36 ms/frame).
- MP4 A/B rejected the same treatment (83.5 → 69.1 fps), so MP4 keeps planes and
  its bytes are identical on both sides (`2 864 409`).
- Whole project, macOS: FFV1 179.015 s / 51.1 fps at 9142 frames; MP4 147.224 s /
  62.1 fps (a second run of the same binary read 132.721 s).

## Retracted this session

- **The 79 ms per-pixel RGBA copy** is a debug-build cost. In release the A/B read
  30.493 s fast against 30.074 s slow on identical input, so the row-copy rewrite
  is kept for readability and debug runs only.
- **The 11–19 s first-frame `renderer()` stall** was wgpu-hal adapter enumeration
  in a debug build (`probe enumerate metal 9.34 s` against 24.27 ms in release).
  Release device setup is 14.3 + 2.0 + 1.1 ms. There is no user-facing stall.
- **"194 text layers per frame"** is wrong: 194 is the number of caption clips,
  and at most one is active at any frame (histogram over 9141 frames: 7789 frames
  with one caption, 1352 with none). Scanning all 194 costs 0.05 ms per frame and
  the glyph cache misses 13 times in a whole export.
- **VP9 accepting NV12 planes**: already measured and rejected in `accepts_nv12`'s
  own comment (23 fps for a hand-written de-interleave against 75 fps for the
  swscale pass); not retried.

## Harness bug found and fixed

`OR_PROJECT_BENCH_FRAMES` truncated the video but not the audio clock, so every
short project row carried 12–14 s of AAC encode in its tail (60 frames: 14.085 s
of tail against 1.03 s of render loop). The tail is now bounded by the exported
frame count's own time and a 60-frame row dropped from 16.586 s to 2.047 s. Any
short row taken before this fix overstates its time by that tail.

## Host noise, recorded so the next session does not chase it

macOS `load average` moved between 2.5 and 15.7 during this session:
`ApplicationsStorageExtension.appex` and `StorageManagementService` scanned the
home directory, and WindowServer plus this session's own GUI renderer hold 4–6
load permanently. The same binary, same 600 frames read 7.186 s and 8.811 s in
two adjacent MP4 runs. macOS rows in this session are therefore reported in
pairs and never as a single number; Debian and Windows were not measured this
session yet.

## State of the three hosts

| Host | Revision | This session |
| --- | --- | --- |
| macOS M5 (`Mac17,3`) | `f91e2276` + uncommitted work | instrumented, A/B measured, gates run |
| Debian i5-13500T | `f91e2276`, clean | not yet synced with this session's change |
| Windows Core 5 120U | `f91e2276`, clean (`.cargo/` untracked) | not yet synced |

## Gates

- `cargo fmt --all -- --check` — pass.
- `cargo clippy -q --workspace --all-targets -- -D warnings` — pass.
- `cargo test -q -p or_media -p or_core -p or_tools -p or_cli` — pass.
- `cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub` — pass (637 tests).
- `cargo test -q -p or_app_bridge --lib` — 59 pass, 1 fail:
  `api::external_tools::tests::a_job_that_needs_a_file_says_which_file` asserts
  that ffmpeg's job asks for no file, which is only true when no companion is
  installed; this host has ffmpeg/lottie/gltf under `~/.or/companions`, so the
  assertion is host state, not a code defect. It is not one of the six lanes and
  predates this session.
- `bash scripts/check-repo.sh` — see the next section.

## Still open

1. Sync this change to Debian and Windows, re-run the same A/B there, and record
   per-host rows (all three hosts must run one revision).
2. Preview/playback benchmark (handover item 2, never measured): frame pacing,
   dropped/late frames, seek latency, audio continuity, cold and warm cache. The
   packed-RGB change also removes the NV12 detour from preview, so preview
   should be measured before and after on this project.
3. Windows decode cost (27–29 ms/frame in the 2026-11-09 rows) — the largest
   single stage on that host and untouched.
4. macOS WebM whole-project row with a fair same-load A/B (handover item 4).
5. Debian captions, blocked on an installed whisper model (handover item 3).

## 2026-11-10 third pass — release rows on three hosts, preview measured, Windows FFmpeg fixed

Revision `26f1e965` (plus the frame-sharing change committed after it) is on all
three hosts. Every number below is a **release** binary; the earlier dev-profile
numbers in this file are superseded.

### Whole-project exports (9142 frames, 1920×1080, Quality)

| Host | FFV1 | WebM | MP4 |
| --- | --- | --- | --- |
| macOS M5 | 78.709 s / 116.1 fps | 304.875 s / 30.0 fps | 118.498 s / 77.1 fps |
| Debian i5-13500T | 168.159 s / 54.4 fps | 257.699 s / 35.5 fps | 107.322 s / 85.2 fps |
| Windows Core 5 120U | 422.047 s / 21.7 fps | 992.807 s / 9.2 fps | 640.539 s / 14.3 fps |

Windows MP4 was measured before its FFmpeg was rebuilt. On the asm build the
same whole-project row is **230.058 s / 39.7 fps** (600 frames: 40.2 fps), so the
shipped Windows build was costing 2.78× the export a user waits for.

### Preview/playback (20 s per pass, 30 fps sequence)

| Host | cold | warm | middle | seek | scrub | audio |
| --- | --- | --- | --- | --- | --- | --- |
| macOS | 29.97, 0 dropped | 29.97, 0 | 29.98, 0 | 51.7 ms | 61.1 ms | ok |
| Debian | 29.82, 3 dropped | 29.92, 1 | 29.94, 1 | 90.2 ms | 76.4 ms | **UNVERIFIED** (no device) |
| Windows | 23.28, 125 dropped | 22.22, 154 | 22.02, 159 | 288.3 ms | 230.0 ms | ok |

### What was found and fixed

- The render call was never the tail: text rasterisation costs 0.1–3 ms and the
  NV12 readback wait 3–8 ms. The tail in the first instrumented run was a debug
  build's adapter initialisation (10.8 s) and a benchmark bug (12–14 s of AAC in
  the writer tail) — both retracted with numbers.
- FFV1 and WebM exports paid a BGRA→NV12 swscale per frame to let the GPU convert
  back to RGB; Packed targets now decode packed RGB. FFV1 1.47–1.63× faster and
  it no longer throws away chroma (the old file was 665 MB, the new one 624 MB).
- `VideoFrame::duplicate` copied 8.3 MB per frame for nothing; it shares now.
- The Windows FFmpeg build is compiled with `--disable-asm` under MSVC, which
  costs 6–10× on the C fallbacks. A rebuilt `--enable-asm` install takes Windows
  MP4 from 14.6 to 35.7 fps at 600 frames. The lane lives in
  `.github/workflows/platform-verification.yml` (`FFMPEG_COMMON_CONFIGURE_ARGS`),
  so the fix belongs there, not in this repo's code.

### Still open

1. Windows preview holds 22–23 fps, not 30: a tick costs 35–45 ms against a
   24 ms export frame, so the tick path needs pipelining.
2. Debian audio continuity is UNVERIFIED: headless ALSA has no output device.
3. macOS WebM whole-project same-load A/B (handover item 4) still missing.
4. Debian captions blocked on a whisper model (handover item 3).
5. The Windows asm build lives outside this repository. Until the lane in
   `.github/workflows/platform-verification.yml` stops passing `--disable-asm`,
   every packaged Windows build pays the 2.78× again.

## 2026-11-10 fourth pass — the viewer frame, and the WebM pair closed

- `ViewerTextureAdapter::publish_rgba` took `&[u8]`, allocated a second 8.3 MB
  buffer and converted into it. On Windows that publish cost 12.8 ms of a 39 ms
  tick. It now takes the pixels by value and converts in place, and the stale
  generation is rejected before the work. Windows preview went 23.1 → 27.5 fps
  (cold), 21.1 → 27.1 (middle), dropped frames 41 → 20 and 69 → 33; macOS
  `preview_publish` 1.46 → 1.16 ms with all three passes still at 29.95–29.99 fps.
- Windows still does not hold 30 fps. The remaining publish cost (9.3 ms) is the
  per-frame allocation, not the swap: the isolated conversion measures 5.2 ms
  with the caller's clone included. The fix is a reused presentation buffer
  across the renderer, the mailbox and Flutter's release callback.
- macOS WebM same-load A/B (handover item 4) is closed: 271.776 s / 33.6 fps and
  275.696 s / 33.2 fps back to back, byte-identical output, 1.4 % spread.
- New instrumentation (`tick_dispatch`, `preview_render`, `preview_publish`)
  stays behind `OR_RENDER_TRACE=1` and named the tick composition above.

### Still open

1. Windows preview 27.5 fps: reuse the presentation buffer (allocation churn),
   and investigate `preview_render` p95 160 ms when a seek lands on a new source.
2. Debian audio continuity is UNVERIFIED: headless ALSA has no output device.
3. Debian captions blocked on a whisper model.
4. The Windows asm FFmpeg build lives outside this repository; until the lane in
   `.github/workflows/platform-verification.yml` drops `--disable-asm`, packaged
   Windows builds pay 2.78× again.

## 2026-11-10 fifth pass — shared software frames

- `FrameLeaseStorage::Software` held `Arc<[u8]>`, so `from_software` copied every
  decoded picture into a second 8.3 MB allocation and the viewer copied it again.
  It now holds `Arc<Vec<u8>>` and wraps the decoder's buffer with `Arc::new`; the
  shared-bytes accessors and `Nv12Planes::from_shared` follow the same type.
- Windows: MP4 16.789 → 13.984 s (35.7 → 42.9 fps, `decode` 25.700 → 20.930 ms),
  WebM 41.202 → 39.818 s, FFV1 26.545 → 25.629 s; whole project MP4 230.058 →
  214.491 s (39.7 → 42.6 fps), FFV1 422.047 → 402.353 s.
- Debian: FFV1 11.653 → 9.364 s (51.5 → 64.1 fps), WebM 17.586 → 17.093 s,
  MP4 7.371 → 7.110 s; whole project FFV1 168.159 → 137.247 s (54.4 → 66.6 fps),
  WebM 257.699 → 255.212 s, MP4 107.322 → 103.291 s.
- macOS: whole project FFV1 78.709 → 71.105 s (116.1 → 128.6 fps), WebM 304.875
  → 302.637 s, MP4 118.498 → 115.714 s; 600-frame rows inside run-to-run spread.
- Preview: Windows 27.5/27.6/27.1 → **29.25/29.47/29.25 fps**, dropped 20–33 →
  6–14, publish 9.3 → 4.63 ms, render median 25.7 → 18.0 ms, seek 278.8 → 240.1
  ms; macOS publish 1.16 → 0.687 ms and seek 51.7 → 23.8 ms with 0 dropped;
  Debian seek 76.9 → 70.7 ms.
- Every output byte count is unchanged, and the gates passed (`fmt`, `clippy -D
  warnings`, the four crate suites, `flutter analyze`/`flutter test` 637,
  `check-repo.sh`). Committed `dbdcfd2c`, documented `bf0e8716`.

## 2026-11-10 sixth pass — the audio deadline, and one experiment reverted

- New `audio_continuity_benchmark` (same module as the preview row) times
  `mix_audio_window_cached` over the whole timeline in 10 ms blocks. macOS: p50
  1.195 / p99 1.665 ms, 0 overruns of 30 471; Debian: 1.013 / 1.137, 0 overruns;
  Windows: 5.633 / 6.564, **7 overruns** and one 18.7 ms block. Every block
  carried signal, so the mixer itself never inserts a silent hole; the Windows
  margin is the thin one.
- macOS three-minute playback passes (`OR_PREVIEW_BENCH_SECONDS=180`): 30.00 fps
  in all three, 0 dropped frames over 5400 presented per pass, tick p95 ≈ 10 ms,
  drift 5 ms, and `pmset -g therm` reported no thermal or performance warning
  before or after. Scrubbing 60 seeks cost p50 41.5 / p95 114.8 ms.
- Tried moving the released 8.3 MB picture out of the publish critical section
  (`state.latest.replace` then drop after the lock). It measured **worse** —
  Windows publish 4.64 → 5.45 ms across two runs — and was reverted; the
  allocator path is hot enough that deferring the free costs more than the
  shorter lock hold saves.

## 2026-11-10 seventh pass — a decoder per seek, thrown away per seek

- `RenderResources` keyed its decoder LRU by preview generation and dropped
  entries whose generation differed. A seek always changes the generation, so
  scrubbing rebuilt a decoder for media that had not changed. Removed the
  generation from the key and from the three decode entry points; the program key
  still retires sessions on a project change.
- Measured with a temporary `OR_SESSION_PER_GENERATION` arm that cleared the
  cache per request (the old behaviour across seeks), back to back:
  macOS scrub p50 `20.0 / 31.2 → 16.0 / 14.2 ms`; Windows scrub p50
  `194.3 / 193.1 → 116.7 / 112.8 ms` and the number of scrubs that landed inside
  the 3 s cap rose from 27 to 41–42 of 60. Seeks were unchanged (macOS 24.7/34.5
  → 25.4/25.6 ms; Windows 231.5/224.1 → 219.1/222.6 ms), as expected: a seek
  lands on a source that may be cold.
- `decoder_opened` in a 20 s macOS preview run: 38 → 14. Playback unchanged
  (29.91–29.98 fps, 0 dropped, drift 5 ms) and all three export profiles still
  produce byte-identical files.
- Gates: `cargo fmt --all` clean, `clippy -p or_app_bridge --all-targets -D
  warnings` clean, `cargo test -p or_app_bridge --lib` 59 passed / 1 pre-existing
  host-state failure (`external_tools`, ffmpeg installed as a companion),
  `check-repo.sh` pass.

### Windows UI journey is no longer blocked

The earlier `RESULT: OR_UI=BLOCKED` was two environment facts, not a defect:

- Flutter lives at `C:\orb\flutter\bin` and is not on the ssh PATH, so
  `scripts/or_ui.py` could not find `flutter.bat`.
- An ssh shell runs in **session 0**; the first retry built the app fine and then
  died at step 20 with `No Impeller context is available`, because the app had no
  GPU surface. `explorer.exe` runs in session 1.

Running the harness from a scheduled task created with `/IT`
(`schtasks /Create /TN OrUiEditor /TR C:\Users\hp\win_ui_editor.cmd … /IT /F`,
with `C:\orb\flutter\bin` and the asm FFmpeg prefix on PATH) gives
**`RESULT: OR_UI=PASS`, `editor-journey`, 54 steps** at `c01f6560`.

### Debian local captions: PASS, not blocked

The checkpoint carried this as BLOCKED on a missing whisper model. The model is
installed on the Debian host now, so the journey was re-run at `c9d6cb7d`:
`local-captions` creates a project, imports the real Vietnamese speech fixture
`scripts/ui_scenarios/vi16.wav`, runs the installed local multilingual model
through Generate Captions, and waits for the reviewed transcript —
**`RESULT: OR_UI=PASS`, 13 steps**. Item G is closed on Debian; no model was
added to the repository and nothing about the caption path changed.

## Final status at `89f79611`

All three hosts carry the same revision and the same 94 media assets
(manifest sha256 `997100617e6d3e2b7a91afe186c0c30490968a71d6983a4ff0d0700e193e9aa2`);
the project file is `baba6bf704ff7451cc35252616f07380611271b0f3645f58cd2e37d9c89b97b7`.

| Item | Status | Evidence |
| --- | --- | --- |
| (A) render tail measured and fixed | **PASS** | `or_render::trace` stages + histograms; text is 0.06–0.15 ms, readback wait 4–8 ms; fixed the NV12 detour and the frame copy |
| (B) preview/playback on three hosts | **PASS** | macOS 29.98/29.91/29.96 fps, 0 dropped, 3-minute run stable; Debian 29.82/29.95/29.91; Windows 29.17/29.63/29.16 |
| seek / scrub latency | **PASS** | seek p50 29.3 / 78.2 / 234.2 ms; scrub p50 14.1 / 31.7 / 121.0 ms (was 51.5 / 76.2 / 194.3) |
| audio continuity | **PASS (mixer) / UNVERIFIED (device on Debian)** | 0 overruns of 30 471 blocks on macOS+Debian, 7 on Windows; Debian has no audio device, so its device path is unmeasured |
| export of the real project, 3 profiles × 3 hosts | **PASS** | table in `docs/reference/export-performance.md`; FFV1 128.6 / 66.6 / 22.7 fps, WebM 30.2 / 35.8 / 15.2, MP4 79.0 / 88.5 / 42.6 |
| (C) native backend work | **PASS** | Windows `--enable-asm` FFmpeg (4.3 ms/frame vs 33.9) adopted, 2.78× on the whole project; Metal/VAAPI adapters declined with measurements |
| (D) cache/proxy | **PASS (decided)** | proxy and staged cache not built, reasons recorded; decoder sessions now survive a seek |
| (E) macOS WebM same-load A/B | **PASS** | 33.6 / 33.2 fps back to back, 1.4 % spread |
| (F) bugs fixed | **PASS** | 5: FFV1 chroma loss, harness audio tail, per-pixel RGBA copy, per-seek decoder rebuild, stale export scenario |
| gates | **PASS** | fmt, clippy, four Rust crates, Flutter analyze + 637 tests, `check-repo.sh` on all three hosts |
| UI journeys | **PASS** | macOS canvas-export-transport / text-journey / save-reopen; Debian editor-journey / local-captions; Windows editor-journey (54 steps, interactive session) |
| (G) Debian captions | **PASS** | local-captions, 13 steps, real Vietnamese speech through the installed model |
| NVIDIA/AMD claims | **NOT CLAIMED** | no such GPU on any host |

### What is still open, and why

- **Debian audio device continuity — UNVERIFIED, not a code result.** The host has
  no output device; ALSA returns `The requested audio output device is not
  available`, and a null sink consumes samples instantly so playback races to the
  end of the timeline. The mixer itself is measured against the callback deadline
  on all three hosts (0 overruns on Debian), which is the part the code controls.
- **Windows preview — 29.2–29.6 fps against a 30 fps sequence.** The remaining
  cost is memory work: `preview_render` medians 18.1 ms and `preview_publish`
  4.6 ms on a host that moves an 8.3 MB frame more slowly than the other two. The
  next lever would be compositing straight into the presented texture instead of
  reading back and re-uploading; that is an architectural change and was not
  attempted inside this pass.
- **shellcheck on Windows** is not installed, so `check-repo.sh` warns that shell
  gates were not linted there; the Rust and Flutter lanes ran fully.

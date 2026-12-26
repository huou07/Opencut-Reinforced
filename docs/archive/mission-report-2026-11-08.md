# Mission report — native performance and product polish

Last reviewed: 2026-11-08

Scope: what the 2026-11-07 mission (hardware profiles, export job detail, CLI
parity, clip keyframes, motion presets and agent animation verbs) shipped, what was verified on each
host, and what remains unverified. Branch `mission/product-completion-2026-11-08` (the 2026-11-07 mission ran on
`mission/hardware-profiles-and-polish`).

Three revisions appear in this report and they are not interchangeable:

- `bacf5cff0150757b0a74fd416e64ed02ef235cd5` is the revision the export rows
  below were recorded at (`perf(export): record the Windows benchmark rows at
  the mission revision`).
- `20543449ec39b52d209d58d6393d7355f45da608` is the revision the closing
  verification ran at (`chore: remove the two unused-mut warnings the checks
  reported`).
- `f1db393cac65c5285780a2b82d3b8d1e95fcd9e3` is the tip that was synced to the
  Debian and Windows checkouts; `git diff 20543449..f1db393c` touches only this
  file, so the three hosts built and tested identical code.

## Shipped

- **Hardware capability report and profiles.** `or_core::hardware` holds the
  pure policy; `or_media::probe_h264_encoders` opens every H.264 candidate the
  build carries (including the VAAPI pool and the CUDA device), `probe_decoders`
  lists the decoders, and `or_render` reports the adapter, backend and device
  type of the device preview and export actually use. Four profiles resolve to
  one encoder with a recorded fallback reason; the choice is made once per
  export job in `ExportRequest::Start.performance`, never in the frame loop.
  Settings → Performance shows the machine, the four profiles, an encoder
  override and a reset; the export dialog names the encoder; the job snapshot
  reports the encoder it opened; `or export start --performance/--encoder`
  carries the same choice for the CLI.
- **Clip keyframes.** Position, scale, rotation and opacity are keyframable per
  clip with linear and three cubic easings, stored as canonical milli-units on
  the visual settings and sampled in the shared frame loop, so preview and
  export animate identically. The inspector adds a keyframe at the playhead and
  edits time, value and easing in the unit the rest of the inspector uses.
- **Per-device conversion choice.** The renderer times the compute conversion
  and the two render passes once on the first composited frame and keeps the
  faster one for the device; Debian keeps the compute pass, Windows the render
  passes.
- **Motion presets.** Fade in, Slide up, Zoom in and Pop write ordinary
  keyframes through the same animation command, so a preset is a starting point
  whose chips stay editable and the project file never stores a preset name.
- **Graphics backend preference.** Settings → Performance stores a backend
  (`auto` or a compiled name) and the app passes it to Rust before the first
  preview, so a machine whose default adapter misbehaves can pick another one;
  an unusable choice falls back to automatic and the report shows both values.
- **Agent animation verbs.** `or timeline add-keyframe` (channel, exact offset,
  value, easing) and `or timeline clear-animation` write the same clip update as
  the inspector, and re-adding an offset replaces that keyframe instead of
  duplicating it. The MCP server exposes `add_keyframe` and `clear_animation`, so
  an agent can build a title animation the same way a person does.
- **Timeline discoverability.** A clip with keyframes shows a diamond badge in
  its timeline block and says "animated" in its accessibility label, so the
  feature is visible without opening the inspector. Verified at `07d91f64` on
  all three hosts in the `keyframes` journey, whose tree dump contains
  `, animated` for the edited clip.
- **One-pass NV12 conversion.** The composited export path converts its RGBA
  target with one compute shader into a tight NV12 buffer instead of two render
  passes and two padded copies, which doubled the composited ceiling on the
  Debian Intel host (52.6 → 109–112 fps render, 59.8–83.2 → 106–112 fps full MP4
  with one text layer). macOS is unchanged within spread; the Windows Intel
  driver runs the compute version about 8 % slower on that workload, recorded as
  a measured tradeoff with a per-device follow-up.
- **Six easings.** Overshoot (back) and Bounce join the four cubic curves, in
  the core model, the bridge/CLI spelling, the inspector dialog (six chips, no
  menu) and the export path. The dialog shows every curve at once, and the
  keyframes journey edits a keyframe to Overshoot and reads
  `0.00s · 50.0% · Overshoot` back on the real inspector on macOS, Debian
  (Weston/Intel GPU) and Windows (interactive session).
- **Templates on Home.** The four most-used starter shapes sit under Home's
  quick actions with an "All templates" link, so a first-time user can start
  from a real project shape without discovering the Library tab first. Picking
  one reuses the ordinary create-project path, and the supplied overlays are
  ordinary text clips. Proven by the `home-template` journey on all three hosts.
- **Harness fixes found by the above.** The UI harness gained `scroll_until`
  (long inspectors build rows lazily) and resolves `copy:` fixtures from the
  repository root; both were found while driving the keyframe journey.

## What the twenty reviewed repositories contributed

No runtime dependency was added; the ideas below were reimplemented in Rust and
Dart inside the existing architecture.

| Idea | Source | What shipped | What stayed deferred |
|---|---|---|---|
| Easing vocabulary and motion presets | GSAP, GSAP skills (MIT text) | Fade in, Slide up, Zoom in and Pop write ordinary keyframes with the four inspector easings; the presets are authored in OR, not copied runtime behaviour | A curve/graph editor |
| Keyframe timeline editing | Motion, Anime.js | Add at playhead, edit time/value/easing, delete, Copy/Paste between clips, deterministic sampling in the Rust frame loop | Stagger across several selected clips |
| Composition templates and scene sequencing | Remotion, Motion Canvas | Already covered by MotionScene; the mission reused it instead of adding a second scene model | A template gallery built on MotionScene assets |
| Typography and vector workflow | Satori, SVGO | Existing text presets and the scene typography schema stay the native path | A Satori-style layout generator; no SVG import pipeline exists |
| Animated vector assets | Rive, dotLottie | Not adopted: the MIT option (`dotlottie-rs`) needs a second asset pipeline | Lottie import behind a capability check, only if user demand appears |
| 3D | Three.js, R3F, Drei | Not adopted: a sidecar renderer would be a second pipeline with no offline-deterministic path today | A separate 3D tool producing a clip |
| Audio preview and media workflow | Howler.js, Mediabunny | Rust decode/playback and the export path already cover it | Nothing |

## Evidence

| Host | Build | Rust tests | Flutter | UI journey | Packaged app |
|---|---|---|---|---|---|
| macOS M5 (Metal, VideoToolbox) | PASS | workspace lib tests 706 pass / 10 ignored (incl. `or_core` 398, `or_render` 52, `or_media` 23, `or_app_bridge` 57); `or_cli` 45 semantic + 4 MCP | analyze clean, 526 widget tests | `performance-profiles.json`, `performance-receipt.json`, `keyframes.json`, `home-template.json`, `export-text.json` PASS | PASS (debug; release build not re-taken this mission) |
| Debian 13 (Weston headless, Mesa GL, UHD 770) | PASS | `cargo check --workspace --all-targets` at `20543449`; `or_core` timeline 77; `or_render` NV12 4; `or_cli` keyframe verb | analyze clean | `performance-profiles-linux.json`, `keyframes.json`, `home-template.json`, `export-text.json` PASS | PASS (debug) |
| Windows 11 (Vulkan preview, Media Foundation) | PASS | `cargo check --workspace --all-targets` at `20543449`; `or_render` NV12 5; `or_core` hardware 11 | analyze clean, `export_flow`/`performance_panel` 10 | `performance-profiles-windows.json`, `keyframes.json`, `home-template.json`, `export-text.json` PASS | PASS (`or_app.exe` window, title, screenshot) |

Benchmarks at this revision (300 frames, idle): macOS MP4 239.6/245.6 fps, MP4 +
one text layer 240.4/234.7 fps, animated scale 238.9/243.8 fps — within the
2026-11-06 spread. Windows (Vulkan Intel Graphics, Media Foundation): full MP4
129.1/127.2 fps, MP4 + text 78.8/82.6, render-only 214.4/210.2 (text 104.4/104.6),
encoder-only 278.1, decoder-only 63.8. Debian (Vulkan UHD 770, `h264_vaapi`): full MP4 video-only
256.0/260.6 fps (was 225), full MP4 + text 101.9–118.3 fps after the one-pass
compute conversion (was 59.8–83.2), render-only video 745.9/779.2,
encoder-only 454.3/447.8, decode-only 273.8/276.8. The composited path still
waits 6–14 ms in the synchronous NV12 readback, so it stays the ceiling on this
iGPU. Rows in [export-performance.md](export-performance.md).

## Claims, stated as evidence allows

- **PASS** — the four profiles resolve against the encoders this machine actually
  opens, fall back with a reason, and the export receipt names the encoder used
  (macOS journey + unit tests on all three hosts).
- **PASS** — keyframes are authored in the real inspector, written through the
  ordinary clip command and read back (`0.00s · 50.0% · Linear`) on macOS, Debian
  under Weston with a real Intel GPU, and Windows in an interactive desktop
  session.
- **PASS** — applying Slide up writes ordinary keyframes and the chip reads back
  (`0.00s · 0.12 · Ease out`) on all three hosts in the same journey.
- **PASS** — one undo removes a motion preset's keyframes, checked in the
  `keyframes` journey after the Slide up chip appears.
- **PASS** — a composited timeline (video + title) exports an MP4 through the
  real dialog on all three hosts (`scripts/ui_scenarios/export-text.json`, 30
  steps, receipt screenshot): macOS, Debian under Weston on the Intel UHD 770 and
  Windows in an interactive session.
- **PASS** — all three checkouts build and run at `20543449` (`cargo check
  --workspace --all-targets` on Debian and Windows, workspace lib tests on
  macOS) and the core editing and export workflows still pass their tests.
- **PASS (all three)** — an export with animated scale keyframes
  (`OR_BENCH_ANIM=1`) stays inside the static spread: macOS 238.9/243.8 vs
  239.6/245.6; Debian 260.6 video and 96.7–119.2 with text; Windows 126.9 video
  and 80.0 with text vs 78.8–88.0 static.
- **PASS (Debian)** — the video-only full pipeline improved from 225 to
  256–261 fps at this revision; the text row is readback-bound and documented.
- **PASS (Windows)** — full MP4 improved from 121 to 127–129 fps, render-only
  video from 188 to 210–214 fps, and one text layer costs about 2x rather than
  the 14x seen on Debian.
- **BLOCKED by hardware** — oneVPL/Quick Sync is absent from every packaged
  FFmpeg build (no `h264_qsv`), and no discrete NVIDIA/AMD device is available
  locally, so those paths are implemented and probed but not benchmarked.
- **Corrected at `b1347dfa`** — the text-vs-no-text ratios above compared two
  different stages: a no-text render with one covering clip takes the direct
  decode path, while a text row composites and waits on a synchronous NV12
  readback. Measured like for like (`OR_BENCH_SCALED=1`, both rows through the
  compositor), one text layer costs 0.7 % on macOS, 1.3 % on Debian and 0.2 % on
  Windows. The full-pipeline text cost that remains (about 25 % on Debian and
  Windows, 1 % on macOS) is the compositor plus GPU conversion replacing the
  copy-free passthrough, not the text layer. Rows and commands in
  [export-performance.md](export-performance.md).

## Closing verification at `20543449`

- `cargo test --workspace --lib`: 706 passed, 0 failed, 10 ignored (the ignored
  ones are the media/export benchmarks that need `OR_BENCH_*` and a source).
- `cargo check --workspace --all-targets`: no warnings beyond the
  `block 0.1.6` future-incompatibility note; the two unused-`mut` warnings from
  earlier revisions are gone.
- `flutter analyze --no-pub`: “No issues found!”; `flutter test`: 526 passed.
- `./scripts/check-repo.sh`: PASS (913 tracked files).
- Debian and Windows checkouts fast-forwarded to the same code and compile;
  their journeys at the same feature set pass (home-template, keyframes/easing,
  composited export), and the final `home-template` run passed on both after the
  last sync.
- Nothing was pushed, tagged or released; the mission left 83 local commits on
  `mission/hardware-profiles-and-polish` over `main`.

## Queued NV12 readback (2026-11-07, later than the rows above)

The composited export used to block the render thread on its own readback:
`composite_layers_nv12` submitted the conversion, waited for that submission
with `PollType::Wait`, repacked both planes and only then returned, so decode,
text rasterisation and the GPU conversion never overlapped. The renderer now
queues that work: `composite_layers_nv12_pending` submits the conversion and the
buffer mapping and returns a `PendingNv12Planes`, the export channel carries the
`Presentation` itself, and the writer thread resolves it before handing the
planes to the encoder. A dropped frame waits for its own submission and unmaps
its buffer in `Drop`, so a pooled staging buffer is never handed out mapped.

Measured as an interleaved A/B in the same session on each host, parent
`69aa1b31` against `02cd025c`, 300 frames, 1080p, one text layer, `--release`:

| Host | Waited readback | Queued readback | Output |
|---|---|---|---|
| Debian 13, UHD 770 (Vulkan, `h264_vaapi`) | 107.9 fps | 190.6 / 193.6 / 198.0 / 201.2 fps | byte-identical, `md5 540f516a…9eb164` |
| Windows 11, Intel Graphics (Vulkan, Media Foundation) | 81.7 / 82.6 fps | 105.2 / 105.2 fps | identical frames |
| macOS M5 (Metal, VideoToolbox) | 179.9 / 196.4 / 212.9 fps | 187.3 / 190.6 / 215.8 / 220.6 fps | `PSNR y:inf`, identical pictures |

The Debian composited row is 1.77× faster with an unchanged file; Windows gains
27 %; macOS is unchanged inside its ±8 % spread. Stage rows are in
[performance/2026-11-07-conversion-and-matrix.md](performance/2026-11-07-conversion-and-matrix.md#2026-11-07-rows--queued-nv12-readback).

The same session closed two other questions with measurements instead of
arguments:

- **Hardware decode** is slower than software decode on both Intel hosts when
  the frames must come back to CPU memory, which is what this compositor needs:
  VA-API + `hwdownload` 610 fps against 743 fps software on Debian, D3D11VA
  253 fps against 264 fps on Windows. Not integrated.
- **Quick Sync.** The packaged FFmpeg builds pass no `--enable-libvpl`, which is
  why no `h264_qsv` exists in them. A oneVPL build was produced and probed on
  the Debian host; device creation fails with `Error creating a MFX session:
  -9` on this UHD 770, so QSV would ship as an encoder that cannot run. AMF is
  not compiled into any prefix at all.

## Starter compositions and the 0.1.22 local release

Four starter compositions ship as app assets —
`apps/or_app/assets/motion_starters/{title-card,name-bar,end-card,quote-card}.ormotion.json`
— and appear at the top of the Motion panel's empty state as `Start from a
starter`. Each is an ordinary MotionScene document, so the flow is the one the
panel already had: the document is copied to
`<motion library root>/starters/<id>.ormotion.json` on use (rewritten every time,
which costs ~3 KB and avoids a version table), parsed and validated before it is
ever offered, then opened as the draft and materialised through the existing
"Add to timeline" path. Nothing new renders them and there is no second asset
pipeline. `crates/or_motion/tests/starter_scenes.rs` keeps the four documents
parseable, 1920x1080, animation-bearing and uniquely identified;
`apps/or_app/test/motion_library_test.dart` covers the copy and the tap-through.

Verified: macOS `python3 scripts/or_ui.py run scripts/ui_scenarios/motion-starter.json`
passes with the tree showing `On timeline · 1920×1080 · 96 frames`; the Windows
and Debian journeys pass the same scenario (insert-to-timeline 7077 ms and
1930 ms against 2249 ms on macOS, measured on the debug bundle).

### The 0.1.22 local release

Built and installed on the three hosts, never published:

| Host | Artifact | Bytes | SHA-256 |
|---|---|---|---|
| macOS 27.2, Apple M5 | `Opencut-Reinforced-0.1.22-arm64.dmg` | 36035782 | `9ea6467e…453202` |
| Windows 11 26200, Intel Core 5 120U | `Opencut-Reinforced-0.1.22-windows-x64-setup.exe` | 21277018 | `f534988b…f4a34` |
| Windows 11 26200 | `or-windows-x64-release.zip` | 28566099 | `c92016e4…a5f71e` |
| Debian 13, i5-13500T | `opencut-reinforced-linux-x64-release.deb` | 23309152 | `50d5b0c5…f2d9d8` |

The full artifact set with install commands, checksums and screenshots lives in
`dist/release-0.1.22/` (`SHA256SUMS.txt`, `README.md`); `dist/` is not tracked.

- **macOS** — `scripts/build_macos_dmg.sh` with
  `OR_WHISPER_CLI_PATH=/tmp/whisper-build/bin/whisper-cli` (whisper.cpp v1.9.4
  built with `-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0`; the debug bundle's copy
  required macOS 26 and failed the deployment-target check). `hdiutil verify`
  reports the checksum valid; the app is installed in `/Applications`,
  `codesign --verify --deep --strict` exits 0 with `Signature=adhoc`, and
  `spctl -a -t exec -vv` **rejects** it — locally signed, not notarized, which is
  the honest state. The installed app was driven by real clicks: Home renders,
  `New Project` opens the dialog, a name typed through System Events is accepted,
  `Choose Folder` creates the project and the editor opens with the Media/Text/
  Audio/Motion panel set. Import and export through the installed bundle were
  **not** completed: the native file panels cannot be driven reliably from the
  harness (⌘⇧G accepts a typed path but Return does not commit it), so those
  remain UNVERIFIED for the installed macOS build.
- **Windows** — the lane's `build,stage,zip,installer` steps produce the setup
  and the ZIP; the ZIP lane's install → launch → replace → uninstall → project
  data preserved round trip passes. The setup was then run silently against the
  same machine, installing `%LOCALAPPDATA%\Programs\Opencut Reinforced`, and the
  installed `or_app.exe` was started in the interactive desktop session
  (scheduled task, session 1) where it reported window title `Opencut Reinforced`
  and rendered Home with its template row and recent projects.
- **Linux** — the release `.deb` builds in 149 s and the packaged journey passes
  in 391 s at `10c28fbe`. Installing it with `dpkg -i` replaced an existing
  0.1.20 package in place, `or version` reports `Opencut Reinforced 0.1.22`, and
  the installed `or_app` renders Home under Xvfb.

Two defects were found by doing this, and both are fixed rather than described:

- the `.deb` shipped no `or` binary while the DMG and the Windows bundle did, so
  a Linux install had no scriptable surface at all; the lane now builds and
  stages `or_cli` and refuses a package whose `or version` disagrees with the
  workspace version (`10c28fbe`);
- the packaged journey tapped a recent-project row at y=968 in a 1440x900 window
  and missed it. `ensureVisible` and `scrollUntilVisible` both stop early because
  the row is off-screen but still in the tree; the journey now scrolls the page
  by its own scroll position first (`f089fa1e`).

## Rust quality review

Reviewed the new policy, keyframe and bridge code against the Rust API
Guidelines and the `rust-review` checks, and fixed what had a real cost:

- the frame loop skipped animation sampling entirely when a clip has no
  keyframes, instead of walking six empty tracks per layer per frame;
- a duplicated `#[allow(dead_code)]` on `AudioClip::playback_rate`;
- `probe_decoders` sat after the test module in `or_media/src/decoder.rs`;
- a nested `if` in the plan-note loop of `or_core/src/hardware.rs`;
- `ProjectHostHandle::start_export` now states why it carries nine optional
  arguments instead of silently tripping the lint.

`cargo fmt --check` is clean. Default clippy on `or_core`, `or_media` and
`or_app_bridge` leaves one pre-existing warning (`ClipSettings` variant size);
the workspace-wide pedantic run is still noisy from older code and was not
turned into a mass refactor.

Five `crates/or_core/tests/project_recovery.rs` tests were failing at the
mission revision because they still asserted schema `9` while the codec writes
schema `11`; they now compare against `CURRENT_PROJECT_SCHEMA_VERSION` and are
named for the current schema instead of `v8`. The workspace suite
(`cargo test --workspace --all-targets --no-fail-fast`) then reports 751 passed,
0 failed across 28 test binaries, and `flutter test` reports 528 passed.

## Remaining work

The broader mission (full audit of decode/composite/encode, 20-repo ideas beyond
the motion presets, cross-host benchmark rows at this revision, and a wider UX
pass) is not finished; this report covers the six increments above and the
evidence they produced. See [roadmap.md](roadmap.md) for the queue.

## Remaining, with the reason

- **Async or GPU-resident readback** — the queued readback shipped (see above)
  and removed the per-frame stall: the render thread no longer waits for its own
  conversion. What is still not done is keeping the frame on the GPU: the planes
  still travel through system memory into FFmpeg. That needs a VAAPI/D3D11
  surface the compositor can write and the encoder can read; wgpu has no such
  interop, so the encoder boundary stays CPU-side with a measured, queued path
  instead of an unmeasured zero-copy claim.
- **Decoder and CPU-worker choice** — the graphics backend now has a stored
  picker (next start, automatic fallback); a decoder picker still needs a
  hardware-decode path the product declined until it is measured, and an
  explicit CPU-worker count would fight the runtime's own scheduling, so both
  are recorded as open rather than faked.
- **Discrete NVIDIA/AMD (NVENC, AMF)** — probed and probed-off paths exist, but no
  such device is attached to the three hosts, so no benchmark is claimed.
- **Template gallery on MotionScene** — four starter compositions ship in the
  Motion panel (see above), which is the "pick a starting point" half of the
  idea. The Library's template cards now show the opening still of the scene
  each template opens with (`library/template_previews.dart`, rendered through
  the panel's own preview call and cached for the session), so a beginner sees
  the result before creating a project. Verified in the real app on macOS
  (`template-stills`, PASS with both image labels) and Debian (Xvfb, software
  GL, PASS); on Windows the scenario reaches the grid but an image frame cannot
  resolve in the SSH session (`Exception: No Impeller context is available`,
  the same window-station limit recorded for media thumbnails), so the Windows
  evidence is the rendered stills from `or motion render` (1920×1080, luma
  YMAX 235) rather than a window capture. Inside the Motion panel the asset
  picker is still a list, and per-asset previews for scenes the user saves
  remain a next step.
- **First-run panel recovery** — the introduction could be dismissed but never
  reopened, so its machine facts and disk warning were lost for good on a
  machine where someone clicked past it. The command palette now offers
  **Show the Introduction** (resets `welcome.json`, returns to Home), and the
  `library-tour` scenario reaches the panel through that command instead of
  assuming first-run state; it passes on macOS, Debian (Xvfb, software GL) and
  the Windows SSH session, and it no longer depends on whatever `welcome.json`
  the machine already had. On Windows the stills cannot decode in that session,
  so the cards show their text fallback (an `errorBuilder` now keeps a failed
  still from reporting a framework error).
- **Masks, graph editor, 3D and vector import** — each is a numbered product
  decision, not a silent omission: masks and the graph editor are PLANNED in
  `docs/reference/product.md`, 3D and Lottie/SVG import were declined in the
  20-repo table because each would add a second renderer or asset pipeline with
  no offline-deterministic path today. Crop, the closed effect set, keyframes
  and text presets cover the same intents on the current renderer.

## 0.1.23 local release (2026-11-08)

Revision `8e4cba4abec3acaeda43c7e2ba9f6ede4d6e689b` on the same local branch,
synced to the Debian and Windows checkouts with `git bundle` (no push, no tag,
no CI). The macOS DMG, the Windows setup/zip and the Debian deb in this section
were built from that revision, installed on their own machine and exercised as
installed applications.

**Shipped since 0.1.22.** Stagger: one entrance preset across a multi-clip
timeline selection, each clip delayed 0–0.5 s, applied per clip so every clip
keeps its own undo step; toolbar button, `A` key, dialog with preset chips and
a delay slider; clips too short for their delay keep their current animation and
are counted in the result message. 542 Flutter tests pass, `flutter analyze`
reports no issues, `scripts/check-repo.sh` passes over 926 tracked files.

**Local artifacts** (SHA-256; install commands in `dist/release-0.1.23/README.md`):

| Host | Artifact | Bytes | SHA-256 |
| --- | --- | --- | --- |
| macOS arm64 | `dist/Opencut-Reinforced-0.1.23-arm64.dmg` | 36055281 | `6df9d8139904d4776de221c8c5e535368a3709786e07b7adf97cf96d03330938` |
| Windows x64 | `Opencut-Reinforced-0.1.23-windows-x64-setup.exe` | 25216732 | `ea74ef0e0025c2bb1a477f46239fcedafaa88093f7f93a858d9203790477a472` |
| Windows x64 | `Opencut-Reinforced-0.1.23-windows-x64.zip` | 34840720 | `952a3bd34bb90c92165cac42e892a733336a3c71fc2b502a80f301b2c218a583` |
| Debian amd64 | `opencut-reinforced-linux-x64-release.deb` | 23316744 | `d9b90b3668f5e9d95f6f5a1b1229ac82751d4733cd7c23dc59b7e0ce179ac789` |

**Installed and exercised on all three hosts** (evidence in
`dist/release-0.1.23/evidence/{macos,linux,windows}`):

- macOS: `hdiutil attach` + `ditto` into `/Applications/Opencut Reinforced.app`;
  `codesign --verify --deep --strict` OK (ad-hoc, **not notarized**); bundled
  `or version` = 0.1.23. A project created through the GUI, media added, a text
  clip with keyframes and a video clip, ⌘S written (rev 10), then three exports:
  MP4 `Encoding with h264_videotoolbox (hardware).` 16988 B h264+aac,
  WebM 11844 B vp9+opus, FFV1 156833 B ffv1+pcm_s16le, all at 1280×720 and
  0.500–0.512 s.
- Debian: `sudo dpkg -i` → `0.1.23+8e4cba4abec3`, `/opt/opencut-reinforced`.
  Desktop GUI runs under `Xvfb :99` (the host has no display server and no
  seat); the viewer reports "Viewer texture unavailable" there, so this is a
  software-GL UI path, not a GPU-compositor result. Export does use the real
  Intel GPU: MP4 job detail `Encoding with h264_vaapi (hardware) — h264_nvenc:
  the device this encoder needs did not open.` 36804 B, WebM 25687 B,
  FFV1 349143 B; `vulkaninfo` reports Intel UHD Graphics 770 (ANV, Mesa 25.0.7)
  and `vainfo` the iHD driver 25.2.3.
- Windows: silent install to `%LOCALAPPDATA%\Programs\Opencut Reinforced`,
  `or_app.exe` ProductVersion 0.1.23+24. The app was started in the interactive
  session 1 through a scheduled task and driven with synthetic input (Flutter
  exposes no UIA tree without an accessibility client): File → Open Project
  opened `win0123.orproj`, Ctrl+S wrote rev 7 with the video and text clips, and
  the three exports succeeded — MP4 `Encoding with h264_mf (hardware) — h264_nvenc:
  the device this encoder needs did not open.` 26821 B, WebM 20528 B,
  FFV1 409435 B — with `ffprobe` confirming h264+aac / vp9+opus /
  ffv1+pcm_s16le.

**Release defect found and fixed here.** The installed Windows app shipped a
0.1.20 `or.exe` while `or_app.exe` was 0.1.23: `scripts/stage_windows_bundle.ps1`
picked the first `*or_app_bridge*.dll` under `apps/or_app/build/windows`, which
was the stale Debug bundle, so the CLI and speech runtime were staged into
`...\runner\Debug` — a directory Inno Setup does not package — and the previous
install's `or.exe` survived in place. The script now prefers a bridge DLL inside
the bundle it is staging and throws when none exists; after restaging, the
installed CLI reports `Opencut Reinforced 0.1.23` and the zip/uninstall test
(`scripts/test_desktop_archive_install.py`) passes. The first 0.1.23 packages
also shipped `ffmpeg-link-probe.exe`, the staging diagnostic; the Windows
stager now deletes it after its checks (the Linux packager already did), and the
artifacts in the table above were rebuilt, uninstalled and installed again: the
fresh install contains no probe, opens the saved project, and exported the three
profiles once more.

**Known limits of this release, with reasons.**

- `h264_mf` refuses the 32×24 canvas a CLI-created project inherits from a
  32×24 fixture: `EXPORT_FAILED … the h264_mf encoder did not open (Generic
  error in an external library)`. The packaged Windows FFmpeg carries only
  `h264_mf`, `h264_nvenc` and `mpeg4`, so there is no software H.264 fallback,
  and the failure message does not name the canvas size. Setting a 1280×720
  canvas makes the same project export. FAIL as shipped behaviour for that
  canvas size; the honest fix is a size-aware message (and, where the build has
  libx264, a software fallback), not a silent resize.
- Debian's GPU claim above covers the export path only. No display server or
  seat exists on that host, so a GPU-composited desktop UI is UNVERIFIED there
  (Xvfb is the software renderer the brief says not to count).
- macOS signing is ad-hoc; Gatekeeper will refuse the DMG on another machine
  without a Developer ID, and this is not notarized.
- NVENC/AMF remain UNVERIFIED for real performance: no such device is attached
  to any of the three hosts.

## 2026-11-08 corrective session — the slow stage is named, the local lab is written down

Three revisions matter here. `552cd16b350fc2549408d4d051ee1483d289e7c6` is
the baseline every "before" row was taken at. `a84642fd72` ("perf(export): name
the slow stage, speed up VAAPI encode, record the local lab") is the revision the
code, the docs and all three installers below were built from. No push, tag, CI
run or public release happened; `scripts/check-repo.sh` passes at `a84642fd`.

### What shipped

- **`OR_EXPORT_TRACE=1`** in `crates/or_app_bridge/src/preview.rs` times
  `decode`, `compose`, `resolve` and `encode` per exported frame and prints
  median/p95/min on completion. This is the diagnostic the earlier sessions were
  missing: it turned "the compositor is slow on Debian" into a measured claim.
- **VAAPI `async_depth=4`** (was the library default of 2) and **low-power VDENC**
  (`low_power=1`, Gen12 fixed-function encoder) in
  `crates/or_media/src/encoder.rs`. Low-power is applied only when a real probe
  opens a 64x64 `h264_vaapi` session with that option and encodes one NV12 frame,
  cached in a `OnceLock`; `OR_VAAPI_OPTIONS`/`OR_VAAPI_ASYNC_DEPTH` stay as
  explicit overrides.
- **`docs/operations/local-lab.md`** with the per-host SSH, GUI, GPU,
  UI-journey, benchmark, packaging and install recipes, and a new
  `### Development` route in `AGENTS.md` whose single Rule now requires reading
  it before a host task or a BLOCKED verdict.
- **Working-tree honesty**: the two readback re-architectures that were tried
  (resolve on the render thread, a dedicated resolver thread) are **not** in the
  tree; both measured worse or identical and were reverted. The NV12 upload
  hypothesis was retired by measurement, not by argument.

### Benchmarks (canonical fixture, 300 frames, 3 reps, medians)

Fixture on all three hosts: `bench1080.mp4`, 11,341,971 bytes, SHA-256
`877f78da1fe16775ee2c11cf745a3ff6ffb78b4687fea3944b307a060c45ea52`.

| Host | Row | Before (`552cd16b`) | After (`a84642fd`) | Change |
| --- | --- | --- | --- | --- |
| Debian UHD 770 | MP4 video-only | 256.3 fps | 274.8 fps | +7.2 % |
| Debian UHD 770 | MP4 + text | 193.6 fps | 210.0 fps | +8.5 % |
| macOS M5 | MP4 video-only | 230.5 fps | 229.5 fps | flat |
| macOS M5 | MP4 + text | 219.5 fps (b1347dfa, not re-run at 552cd16b) | 223.5 fps | flat |
| Windows Intel | MP4 video-only | 131.2 fps | 131.7 fps | flat |
| Windows Intel | MP4 + text | 104.2 fps | 104.6 fps | flat |

Stage medians at the same revision: Debian decode 3.19 ms / compose 0.97 ms /
resolve 0.85 ms / encode 4.74 ms; macOS decode 1.49 ms / compose 1.62 ms /
resolve 0.46 ms / encode 2.01 ms; Windows decode 7.33 ms / compose 0.99 ms /
resolve 2.24 ms / encode 3.68 ms. So macOS and Debian wait on the encoder, and
**Windows waits on its render thread** — its software decode costs 7.3 ms inside
an export against 4.8 ms standalone. The full tables, the rejected readback
variants, the wgpu upload probe and the decode-thread matrix are in
`docs/reference/export-performance.md`; the per-host encoder choice is in
`docs/reference/hardware-profiles.md`.

### Per-item status

| Item | Status | Evidence |
| --- | --- | --- |
| Local lab runbook + AGENTS routing | PASS | `docs/operations/local-lab.md`, `AGENTS.md` at `a84642fd`; `check-repo.sh` passes |
| Debian GUI on Weston + Mesa, real GPU | PASS | `performance-profiles-linux.json` and `export-text.json` journeys PASS under `weston --backend=headless-backend.so`, app reports `h264_vaapi (hardware)`; screenshots in `dist/release-0.1.24/evidence/debian/` |
| Windows GUI in an interactive desktop session | PASS | scheduled-task journeys (not session 0): motion-starter 14 steps PASS, export-text 30 steps PASS with `Export complete` |
| Synchronous NV12 readback handled | PASS | queued readback already shipped; both synchronous/dedicated-resolver variants measured and rejected (Debian 111/109/99 fps vs 190-204) |
| Async / double-buffered readback | PASS as a measurement | resolver-thread pipeline: macOS 214.1/223.5/216.1/217.4, Debian 195.9/198.2/203.8/198.4 — indistinguishable, reverted |
| GPU-resident encoder input | UNVERIFIED | VAAPI already consumes its own surfaces (`HardwareFrames::vaapi`); wgpu exposes no VAAPI/D3D11VA import, so an NV12 texture never enters the encoder directly on any host |
| Hardware decode (VAAPI/D3D11VA/VideoToolbox) | FAIL as an opt-in | measured slower with copy-back: Debian 610 vs 743 fps, Windows 253 vs 264, macOS 4K 150 vs 1176; not integrated |
| Intel Quick Sync / oneVPL | BLOCKED (with evidence) | packaged FFmpeg is built without `--enable-libvpl` (no `h264_qsv` encoder); a oneVPL build on the Debian host failed `Error creating a MFX session: -9` on the UHD 770 |
| Concurrency / render-ahead depth | PASS | depth 1/2/3/4/8 sweep: no gain beyond the shipped 2 (190-204 fps across all depths) |
| Decode thread scheduling | PASS as a measurement | `OR_DECODE_THREADS`: 2 costs ~10 %, 4 is within ±2 %; no default change |
| P-core / E-core pinning | UNVERIFIED | nothing pinned or scheduled per core this session; no per-core counters were recorded |
| Text / subtitle cost | PASS | cached text layer adds 0.7 % (macOS), ~1.3 % (Debian), 0.2 % (Windows) — not the Debian bottleneck (compose 0.97 ms) |
| NVENC / AMF adapters | UNVERIFIED | no such device on any host; capability detection lists the encoder but no performance claim is made |
| Discrete GPU fallback | DEFERRED | adapter and capability detection exist in `hardware-profiles`; untested against real hardware, so no fallback path was claimed |
| 20-repository re-read → features | PARTIAL | `docs/reference/technology-review.md` re-checked against this revision; the one adoptable idea (spring/overshoot easing) is already shipped as the `ease_out_back` preset and `easing_curve` Bézier; no new prototype was built this session |
| Whole-app UX audit | PARTIAL | audited surfaces and findings recorded below; no new UI shipped this session |
| Three installers built and installed | PASS | macOS DMG, Windows setup + zip, Debian deb at `a84642fd`, all three installed and version-checked (table below) |
| Installed-app edit/export on macOS and Debian | UNVERIFIED | macOS: the installed bundle launches (screenshot) but the CLI cannot export through it and the window has no driveable seat this session; Debian: no seat under Weston, so synthetic input cannot reach the installed GUI. Both are covered by the packaged-bundle journeys at the same revision, which do export |
| Installed-app edit/export on Windows | PASS | export journey against the installed-era build: 30 steps, `Export complete`, screenshot |

### UX audit findings (no code changed this session)

- The export dialog already names the encoder it opened (`h264_vaapi
  (hardware)` / `libx264 (software)`), which is the surface that made the
  Weston verification possible; the performance-controls panel exposes the same
  plan, so a user can see the fallback without opening logs.
- The motion inspector shows the easing preset and duration/overshoot inline
  (`0.00s · 50.0% · Overshoot`), so the Bézier capability is discoverable rather
  than hidden behind a schema field.
- Remaining gaps: the Windows export failure for a 32×24 canvas still does not
  name the canvas size; the new `OR_EXPORT_TRACE` diagnostic is environment-only
  and has no in-app counterpart; and there is no in-app surface that reports
  which readback path was taken. Each of these is a small, concrete follow-up and
  none was implemented here.

### Installers (local only; `dist/` is gitignored)

| Platform | File | Bytes | SHA-256 |
| --- | --- | --- | --- |
| macOS 13+ arm64 | `dist/release-0.1.24/macos/Opencut-Reinforced-0.1.24-arm64.dmg` | 36,065,265 | `b083b92b6bf96699a1b6fc6660d863a41b97b8a9ed1df9248f728dcc2e9118e5` |
| Windows 11 x64 | `dist/release-0.1.24/windows/Opencut-Reinforced-0.1.24-windows-x64-setup.exe` | 25,226,598 | `934998e6ff5ca95bf2c6ee4407476f84813110dc5905035057c65a3d215c64c6` |
| Windows portable | `dist/release-0.1.24/windows/or-windows-x64-release.zip` | 34,857,067 | `74570d944b4b9b249cf49e416cf0ec6449cf687ac69d8959371f8af6a4de64ed` |
| Debian amd64 | `dist/release-0.1.24/linux/opencut-reinforced-linux-x64-release.deb` | 23,326,716 | `b5ea3c68422782416b49ddef329087dec153823906ea27425a54c6a6795af720` |

Installed and version-checked at `a84642fd`: macOS `codesign --verify --deep
--strict` OK and `or version` → `Opencut Reinforced 0.1.24`; Debian
`dpkg -s opencut-reinforced` → `Version: 0.1.24+a84642fd7294`; Windows
`or.exe version` → `Opencut Reinforced 0.1.24` and `or_app.exe` ProductVersion
`0.1.24+25`.

### What this session did not do

- No split decode/composite pipeline on Windows, which the trace says is the next
  real win there (decode is the render thread's serial work).
- No hardware-decode integration, no Quick Sync path, no NVENC/AMF performance
  claim — the hardware to test it is not attached, and the software path is
  faster with copy-back on all three hosts.
- No P-core/E-core scheduling or per-core counters.
- No new UI feature, no new prototype out of the twenty repositories, and the UX
  findings above are recorded rather than implemented.
- No installed-app export on macOS or Debian (reasons above); the export path is
  covered by the packaged journeys at the same revision.

## 2026-11-08 product completion

Scope: the follow-up mission that finished the export path on the installed macOS
app, collapsed the performance presets into one automatic mode, added the two
template kinds, and re-checked the three hosts. Everything here was built and
tested locally; nothing was pushed.

### The revision all three machines ran

`35fb3bc97e` — branch `mission/product-completion-2026-11-08`, on the macOS
checkout, on `~/or-mission` (Debian) and on `C:\Users\hp\src\or-mission`
(Windows). The DMG, the DEB and the Windows setup/zip below were built from that
revision and installed from the artifacts. The code revision the first pass of
these rows was taken at is `5db52705`; `35fb3bc9` adds the palette entry to the
edit styles and nothing that touches export.

### Fixed: export on the installed macOS app

The report's "export on the installed macOS app no longer works" was three
separate defects, and each is now reproduced, root-caused and covered:

1. **A project without a sequence frame rate failed inside the export.** The
   bridge answers `SEQUENCE_FRAME_RATE_REQUIRED` / `set the sequence frame rate
   before exporting`, and the app surfaced that raw string in the top bar with
   nothing to act on. `ExportFlow.start` now asks for a rate first
   (`_ensureFrameRate` → `timelineSequenceSettings` → `setTimelineSequenceFrameRate`)
   and shows `Set a frame rate to export` with the same 23.976–60 choices the New
   Project dialog offers. Exporting uses the post-set revision.
2. **The destination was a folder chooser whose OK could carry no URL.**
   `NSOpenPanel` in directory mode returns `.OK` with a nil `panel.url` when no
   row is highlighted, `chooseExportFolder` answered `result(nil)`, and
   `ExportFlow.start` returned on a null destination with no status and no
   error — an export that silently did nothing. The macOS side is now an
   `NSSavePanel` (`Choose where to save this export.`, editable `Save As:`,
   `allowedContentTypes` from the profile, an `enforceExtension` guard that keeps
   the profile's container, and a bookmark stored for the parent folder), and a
   bookmark that cannot be stored no longer fails the export.
3. **Two pieces of copy described the wrong thing.** The save panel named the
   original suggested file even after a rename (`Choose where to save
   Repro.mp4.`), and the export summary mixed an encode-speed axis into an
   output-quality line (`WebM video · 1080p · faster encode`). They are now
   `Choose where to save this export.` and `… · quicker export`.

Verified on the installed app: `Export` → `Share or upload` → `Continue` →
`NSSavePanel` (`Save As:`, `Where:`, `Export`) → the panel's own replace confirm
→ `/tmp/or-evidence/Repro.mp4`, 11,267,668 B, `h264` 1920×1080 30/1 + `aac`,
10.005 s, SHA-256 `2f66d57c…1b90` at `35fb3bc9` (`49f7e901…d6d4a` at `5db52705`), status `Exported Repro.mp4 • 10.7 MB`,
`Encoding with h264_videotoolbox (hardware).`, toast `Export complete`. MP4, WebM
(vp9/opus) and FFV1 (ffv1/pcm_s16le) were each exported through the installed app's
GUI at 0.1.24 and re-verified for MP4 at 0.1.25.

### Fixed: the autosave badge on an idle project

An idle, saved project showed `Autosave needs attention`. `_autosaveAttempt`
answered `false` for "no session", "no project" and "project not dirty", and the
controller read `false` as a failed checkpoint. `AutosaveOutcome {saved, failed,
skipped}` now distinguishes them: `skipped` clears the label, `failed` says
`Recovery copy did not save`. After 35 s idle on the installed 0.1.25 build there
is no warning; the regression test is `a project with nothing to save clears the
attention label`.

### Changed: one performance mode

`PerformanceProfile` has a single `Automatic` variant; the retired names still
parse so old settings and scripts keep working. The choice is a per-workload
plan (preview/render, composite, decode, encode) resolved once per job from the
probed capabilities, preferring the platform encoder (`h264_videotoolbox`,
`h264_vaapi`, `h264_mf`) and recording why it fell back. Settings → Performance
shows the machine, the four workload rows with their reasons, `Re-detect`, the
encoder and graphics-backend overrides, and `Reset to Automatic`; the export
dialog names the encoder instead of offering performance tiles. Export quality,
resolution and codec stay in the export dialog because they are output choices.
Verified in the UI on all three hosts (`scripts/ui_scenarios/performance-profiles*.json`
→ `RESULT: OR_UI=PASS`), and the macOS panel reads `Preview and render Metal •
Apple M5`, `Composite Metal`, `Decode software`, `Encode h264_videotoolbox
(hardware)`.

### Added: edit styles and creative directions

`Project formats` stay the project starters (Landscape 1080p, Vertical short,
Square, Tutorial). Two new kinds sit beside them in Library → Templates:

- **Edit styles** (cinematic documentary, fast-paced educational, personal vlog,
  product showcase, interview/storytelling) cut the media already in the project
  into a first assembly: shot selection, order, hook length and per-shot length
  are style rules, and the plan is reviewed before it is applied. The result is
  real clips, a title clip and ordinary history entries — not a render.
- **Creative directions** (the five briefs) describe method, not a story: voice,
  script structure, storytelling, graphics, captions, editing and audio. `Read the
  brief` shows it, `Copy brief` puts Markdown on the clipboard for an agent, and
  `Keep a copy` edits a personal version stored in
  `creative-directions.v1.json`.

Neither kind needs a provider: the cut is planned locally and deterministically,
nothing is uploaded, and a project without media is told why it cannot build yet.
`docs/features/templates.md` records the rules and what each apply writes.

### Measured

macOS M5, `OR_BENCH_FRAMES=300`, `OR_BENCH_SOURCE=/tmp/or-bench/bench1080.mp4`:

| Row | This revision | Report baseline |
| --- | --- | --- |
| MP4 quality, one clip | 245.3 fps / 11,267,668 B | 241.8–244.4 fps |
| MP4 quality + text | 236.7 and 237.4 fps / 11,732,698 B | 223.6 fps |

Adjusting the report baseline: the MP4 rows are unchanged within noise and the
text row is faster, so the export changes did not cost throughput.

### Packages, installed and checked

| Host | Package | Bytes | SHA-256 |
| --- | --- | --- | --- |
| macOS | `dist/Opencut-Reinforced-0.1.25-arm64.dmg` | 36,112,708 | `6df2a3f7d5bb6223c5945d3ba734487d9e76593c02e275048dcc0a4575527ef7` |
| Debian | `apps/or_app/build/local-lanes/opencut-reinforced-linux-x64-release.deb` | 23,349,696 | `f82e4b583027ecec7f421d5b301c983319e43462f4fcf6a08569541431d12a26` |
| Windows | `apps/or_app/build/windows/Opencut-Reinforced-0.1.25-windows-x64-setup.exe` | 25,248,664 | `255aafd98e14475231e388dabeb6ec41908a53efb93f77a58bcccfc27026bde4` |
| Windows | `apps/or_app/build/windows/or-windows-x64-release.zip` | 34,892,597 | `87f2388ec01542ec46d3ccf359166e914243f2fde742983a192dfb673189a2ce` |

The earlier pass at `5db52705` produced the same DMG/DEB/setup/zip names with
different bytes (DMG `65b60324…`, DEB `67fd5278…`, setup `29ec88a8…`, zip
`d66c0771…`); those were the artifacts the first installed-app checks used.

Every package was installed from the artifact, not from a build directory:
`ditto` from the DMG into `/Applications` (`or version` → `Opencut Reinforced
0.1.25`), `dpkg -i` on Debian (`/opt/opencut-reinforced/or version` → 0.1.25),
and the Inno setup into `%LOCALAPPDATA%\Programs\Opencut Reinforced`
(`or.exe version` → 0.1.25). The installed macOS app opened a project, took a
frame-rate edit, saved it (the file moved to `sequence_frame_rate {30,1}` at
revision 4), quit, reopened with `Frame rate 30 fps` / `Duration 10.00 s` /
`1 track • 1 clip` / `Saved to disk`, and exported the MP4 above. The Debian and
Windows lanes each installed their payload, launched it, ran the packaged
product journey and exported:

- Debian `RESULT: LOCAL_LANE=PASS` at `35fb3bc9` — `deb PASS 86.72s`,
  `journey PASS 392.71s` (`5db52705`: 101.46s/392.56s; `562e74c7`: also passed).
- Windows `WINDOWS_LANE=PASS` at `35fb3bc9`, `5db52705` and `562e74c7`, each
  ending with `OK desktop ZIP install, replacement and removal`.

### Hand-driven journey on the installed app (0.1.25)

Rather than trusting the packaged journey alone, the installed macOS app was
driven by hand from an empty session to a finished export. Every step below is
the user's step, not a test hook.

1. `⌘N` → `New Project`: typed `Audit Journey 0125`, left the frame rate at
   `30 fps` (`Used for playback timecode and export.`), `Continue`, then the
   folder chooser `Choose Folder` (the app asks where the `.orproj` goes; the
   folder it shows wins when nothing is highlighted).
2. `⌘I` → the native import panel → `⌘⇧G` → `/tmp/or-bench` → `bench1080.mp4`.
   The library card read `bench1080.mp4 / mov, mp4, m4a, 3gp, 3g2, mj2 • 12 s •
   1920×1080 h264` and the counter `1 item`.
3. The empty timeline offered `Put your first clip on the timeline` with an
   `Add first clip` button; one press put the clip on a video track and the
   Inspector read `1 track • 1 clip`.
4. Selected the clip (clicking the clip block), moved the playhead to `00:05`
   and pressed `S`: `1 track • 2 clips`. `⌘Z` → `1 clip`, `⌘⇧Z` → `2 clips`.
5. `⌘S` → title `Audit Journey 0125 • Saved`, Inspector `Saved to disk`. The
   file landed at `/private/tmp/or-evidence/Audit Journey 0125.orproj`.
6. `⌘Q`, relaunch, Home → `Recent Projects` row (subtitle
   `/private/tmp/or-evidence/Audit Journey 0125.orproj • Last opened Sun, Nov 8`),
   click → the editor reopened with `1 track • 2 clips` and `Saved to disk`.
7. `⌘E` → `WHAT IS THIS FOR?` → `Share or upload` → `Continue` → the
   `NSSavePanel` (`Choose where to save this export.`, `Save As: Journey 0125`,
   `Where:` the last folder) → `Export`.

Result: `/private/tmp/or-bench/Journey 0125.mp4`, 13,482,829 B, `h264`
1920×1080 `30/1` + `aac`, duration 12.010000 (the 12 s source; the split is
lossless), SHA-256
`ed5bb37ffadb544dfc88999e1a756f3257679ccb897e3611c310b78fe504deff`. The status
line read `Exported Journey 0125.mp4 • 12.9 MB` with
`Encoding with h264_videotoolbox (hardware).` and the `Export complete` toast.

The same project then went out as the other two containers through the same
dialog, so all three formats are now verified from a project a person built:

| Row | File | Bytes | Probe | SHA-256 |
| --- | --- | --- | --- | --- |
| WebM (`Smaller file`) | `/private/tmp/or-bench/Journey 0125 webm.webm` | 9,277,241 | `vp9` 1920×1080 `30/1` + `opus`, `matroska,webm`, 12.008000 | `edcadddde5aee1946086d10f266975a4c12ac9dfe08c2a52692a02d7a67ebd23` |
| FFV1 (`Keep every pixel`) | `/private/tmp/or-bench/Journey 0125 ffv1.mkv` | 94,529,801 | `ffv1` `bgra` 1920×1080 `30/1` + `pcm_s16le`, 12.000000 | `69b92ce3a8f7e3517741474ad4aef6301577ab260e8086c38a51bddb5c46602a` |

The dialog summary lines read `WebM video • 1080p • quicker export` and
`Matroska lossless • project resolution • lossless`, and the status lines named
the sizes (`8.8 MB`, `90.2 MB`).

The text path went through the same session. The `Text` panel is reachable by
clicking the tab (its body reads `Titles and captions live on their own tracks.`
with `Add text track`, `Add caption track`, `Import captions…`,
`Export captions…`) and `Add text track` added a second rail row without touching
the video track. A title clip is made from the timeline's `+` menu
(`Add video track`, `Add audio track`, `Add text track`, `Add caption track`,
`Add title`, `Add caption`, `Add marker at playhead`, `Import captions (SRT)…`,
`Export captions (SRT)…`): `Add title` opened an `Add Title` dialog with a
`Title text` field, a shadow/background box toggle and the note `New clips start
at the preview playhead.`; typing `Journey Title` and pressing `Add` produced
`2 tracks • 4 clips` with `Text: Journey Title` on the text rail.

That project exported to `/private/tmp/or-bench/Journey 0125 text.mp4`,
14,022,023 B, `h264` 1920×1080 + `aac`, duration 14.101000 (the 3 s title starts
at the playhead past the 12 s picture, so the file is longer than the clip — the
dialog says so in advance). A frame pulled at 12.6 s with `ffmpeg -ss 12.6 … -frames:v 1`
OCR'd as `Journey Title`, so text really is composited into the delivered file
rather than only drawn in the viewer.

The `1`–`4` panel shortcuts do work, but only for real key codes: an AppleScript
`keystroke "1"` (a unicode keystroke) never reached the `LogicalKeyboardKey.digit1`
binding while `key code 18` did. That is a harness fact, not an app defect, and it
is recorded here so a later session does not report the shortcuts as broken.

### Status

PASS: macOS installed-app export for MP4, WebM and FFV1 through the GUI, the last
two from a project built by hand in the same session; the macOS save panel,
frame-rate guard, autosave badge and recent-project labels;
one-mode Performance on all three hosts; edit styles and creative directions in
the Library; the three installers and their installed payloads; the Debian and
Windows lanes; the macOS export UI scenario and benchmark rows.

UNVERIFIED: real NVIDIA or AMD hardware (no device attached — detection, adapter
selection, fallback and tests exist, throughput does not); the Windows and Debian
installed GUIs were exercised by the packaged journeys and the UI scenarios, not
by hand on a desktop session; 4K and long multi-track projects have no
measurement row at this revision.

DEFERRED: the twenty-repository prototypes beyond the template work (composition
reuse, vector/SVG, 3D and audio-graph ideas are recorded in
`docs/reference/technology-review.md` with adoption verdicts, not shipped as
features); the FFV1 profile writes `bgra` from a `yuv420p` source.

The editor gap closed after the first draft of this section: ⌘K → `Build a Cut in
an Edit Style…` opens `EditStylePickerDialog` with the five styles and the same
plan review the Library cards use (`apps/or_app/lib/screens/edit_style_plan_dialog.dart`,
wired through `_chooseEditStyle`). Verified in the Release bundle: the palette
lists the action, the picker lists all five styles, and choosing `Fast-paced
educational` opened `Build a Fast-paced educational cut` with the Undo note.

`apps/or_app/test/motion_library_test.dart` `an empty composition offers the
bundled starters` failed once inside a full-suite run and passed alone and in the
two full runs that followed; it is recorded here as an observed flake, not a
fixed defect.

## 0.1.27 row, 2026-11-08

Built and installed from the artifacts at `e6c03077 chore(release): 0.1.27`
(lane revision for both hosts' lanes is the same commit):

| Artifact | Bytes | SHA-256 |
|---|---|---|
| macOS `dist/Opencut-Reinforced-0.1.27-arm64.dmg` | 36,115,495 | `14b008a69f070569c90f7eb1888dd8366eb34da7661aed8946848edbf629c24d` |
| Debian `opencut-reinforced-linux-x64-release.deb` | 23,360,880 | `cc539f4eb92c5a97522a64521e8696362d802a88713bc93f400a0738b15f2f80` |
| Windows setup `Opencut-Reinforced-0.1.27-windows-x64-setup.exe` | 25,250,268 | `976f85d3a1362188f553f91faf7d7b383bf69bfefe2360611d3f8abaa5a8df87` |
| Windows portable `or-windows-x64-release.zip` | 34,897,501 | `0b9287e452ce21331cfc09a5de5874c7b650eb7e74b40e624b891b9bfd04bfdb` |

Each was installed on its own host and reported the new version
(`or version` → `Opencut Reinforced 0.1.27` on macOS and Debian;
`or.exe version` → the same on Windows from
`%LOCALAPPDATA%\Programs\Opencut Reinforced`).

**What the installed macOS app was driven through by hand:** Library →
Creative directions → `Read the brief` on a bundled direction → `Keep a copy`
(`Kept "Modern tech explainer (mine)" in your directions.`), then `Edit` on that
copy, rename to `Modern tech explainer v2`, `Save` → `Direction saved: Modern
tech explainer v2.`, and after quit/relaunch the Library still showed the new
name (the store file is `creative-directions.v1.json`). This is the first build
where `Edit` opens the editor at all: `886af845` pushed the editor in the same
frame the brief was popped, so the pop removed the editor and the button looked
dead; `e8f49f97` closes the brief first and opens the editor on the next frame,
guarded by `apps/or_app/test/creative_direction_edit_handoff_test.dart`.

**Export from the installed app:** opened `Audit Journey 0125` (2 tracks, 4
clips, 14.1 s with a 3 s title), `Export` → `Share or upload` → `Continue` →
NSSavePanel named `Journey 0127` → `/private/tmp/or-evidence/Journey 0127.mp4`,
14,022,260 B, `h264` 1920×1080 + `aac`, 14.101 s,
SHA-256 `5415b953d3c4ca947f23b1176c722de83ab3cea89477671e648a8f07e1e0c82c`,
status `Exported Journey 0127.mp4 • 13.4 MB` and
`Encoding with h264_videotoolbox (hardware).`

**Lanes at `e6c03077`:** Debian `RESULT: LOCAL_LANE=PASS` (`deb` 101 s,
`journey`), Windows `WINDOWS_LANE=PASS` (build, stage, journey, zip, installer,
`=== OK desktop ZIP install, replacement and removal`). A lane that reports
`BLOCKED … pinned FFmpeg 8 prefix` is missing `OR_LANE_FFMPEG_PREFIX` /
`OR_LANE_CODEC_PREFIX`; a lane that starts at the wrong revision is a checkout
blocked by a modified `Cargo.lock` — `git reset --hard bundle/pc` first.

### Installed packages: three-host export parity, 2026-11-08

The three installed 0.1.27 packages were then asked to export the same three
profiles from their own UI hosts, using only the `or` binary that ships inside
the package (`or export start --attach <live pointer> --profile mp4|webm|ffv1`).
Every row below is an actual file produced by the installed app, probed with the
packaged `ffprobe`; the files and `ffprobe` text live in
`dist/release-0.1.27/evidence/{macos,windows,linux}/`.

| Host | Project on the installed app | MP4 (hardware path) | WebM (vp9/opus) | Lossless (ffv1/pcm_s16le) |
|---|---|---|---|---|
| macOS 0.1.27 | `Audit Journey 0125`, 2 tracks, 1920×1080, 14.1 s | 14,022,260 B, `h264_videotoolbox` | 9,554,249 B | 100,064,125 B |
| Windows 0.1.27 | `Windows 0123 Release`, 2 tracks, 1280×720, 0.5 s | 26,821 B, `h264_mf` | 20,528 B | 409,435 B |
| Debian 0.1.27 | `Debian 0127 Release`, 2 tracks, 1920×1080, 14 s | 17,421,813 B, `h264_vaapi` | 6,730,697 B | 489,643,126 B |

All nine outputs probe as the expected codec pairs at 30 fps (h264/aac,
vp9/opus, ffv1/pcm_s16le, 48 kHz audio). The Windows project is a 0.5 s smoke
clip, so its byte sizes are not comparable with the 14 s rows — this table is
evidence that MP4/WebM/lossless export works from the installed package on each
host, not a cross-host performance comparison.

Debian detail: the deb rebuilt at `f78de83d` is 23,355,356 B,
SHA-256 `5edeaa33d1e3360736cd93222b63cf408a63a5be9053b939c53e5c09d2fd8180`;
`LOCAL_LANE=PASS` (`deb` 86.36 s, `journey` 392.99 s). The GUI was driven on
`Xvfb :99`, so the viewer panel still says `Viewer texture unavailable`; the
hardware evidence for that host is `vainfo` (Intel iHD 25.2.3) plus the
`h264_vaapi` detail on the MP4 job, not the Xvfb GL path.

Windows detail: packaged FFmpeg exposes `h264_mf`, `h264_nvenc` and `mpeg4` but
no libx264, and the MP4 job names `h264_mf` with the `h264_nvenc` fallback line
("the device this encoder needs did not open"). With the 32×24 canvas inherited
from the tiny fixture, `h264_mf` fails `EXPORT_FAILED … the encoder did not
open`; a 1280×720 canvas succeeds. The message names no cause, which is a UX
gap rather than an encoder bug.

### Installed-package export throughput, 2026-11-08

Measured on the installed 0.1.27 packages, three runs each, same command shape
(`or export start --attach <live pointer> --destination … --profile mp4 --json`);
the CLI returns when the job reaches a terminal state, so the wall time below is
the whole decode → composite → encode → mux job. No build was running on the
hosts while these ran (Debian load average 0.14/0.58; macOS 1.9; the Windows
host is shared).

| Host | Workload | Frames | Runs (ms) | Median | Steady-state |
|---|---|---|---|---|---|
| macOS M5, 10 cores, 16 GB | 3840×2160, text over clip, 64 s | 1,920 | 26,777 / 26,756 / 26,742 | 26,756 ms | ≈71.7 fps (h264_videotoolbox) |
| Debian i5-13500T, 20 threads, Intel UHD 770 | 1920×1080, 14 s clip + 3 s title | 420 | 2,013 / 2,014 / 2,015 | 2,014 ms | ≈208.5 fps (h264_vaapi) |
| Windows 11, Core 5 120U, 10 cores | 1920×1080, 14 s clip + 3 s title | 420 | 4,054 / 3,538 / 4,070 | 4,054 ms | ≈103.6 fps (h264_mf) |

Two rules apply to this table: the macOS row is a 4K project and the other two
are 1080p, so it says what the macOS host does on its own workload and **must
not** be used to rank machines; and the Windows row has a 13 % spread (a shared
host and a per-job Media Foundation start-up), so its median is the number to
quote. These are export-job wall times at revision `f78de83d`, not the
per-frame stage breakdowns that `OR_EXPORT_TRACE=1` prints.

The same files are probed in `dist/release-0.1.27/evidence/ffprobe.txt`; the
three JPEG-free smoke outputs are byte-identical in size between 0.1.23 and
0.1.27 on Windows (26,821 / 20,528 / 409,435 B), which is consistent with a
packaging-only change between those builds.

## Final-revision GUI journeys, 2026-11-08

At `e9b24ece` (code identical to `e6c03077`; only a harness scenario and a doc
follow), the same two semantic journeys were driven on every host:

| Scenario | macOS (native) | Debian (Weston headless) | Windows (desktop session) |
|---|---|---|---|
| `editor-journey` | PASS (earlier, same code) | `RESULT: OR_UI=PASS` | `RESULT: OR_UI=PASS` |
| `templates-edit-style` (new) | `RESULT: OR_UI=PASS` | `RESULT: OR_UI=PASS` | `RESULT: OR_UI=PASS` |

`templates-edit-style` is the check that the template work is a workflow and not
a set of cards: it makes a project, imports a clip, inserts it on the timeline,
opens the command palette, chooses `Build a Cut in an Edit Style…`, picks
`Cinematic documentary` from the picker, reads the plan (including the Undo
note) and cancels — on all three hosts.

**Blocked run, then a real one (Debian).** The first attempt returned
`RESULT: OR_UI=BLOCKED` because a stale `or session serve` from an earlier lane
still held `/tmp/aeh-native-ui-1000.lock`; after killing it the second attempt
failed with `Unable to start the app on the device`, because Weston had exited
while its socket file stayed behind. Restarting the compositor
(`weston --backend=headless-backend.so --socket=or-wayland --width=1440
--height=900`) and rerunning produced the PASS above. Both states are worth
recognising: a lock holder is not the same fault as a dead compositor.

**Flake closed.** `apps/or_app/test/motion_library_test.dart` "an empty
composition offers the bundled starters" waited a fixed 20 ms for real
filesystem work, which a busy full-suite run can miss; it now polls
`controller.hasDraft` for up to two seconds (`41c86d04`). Full suite: 585 pass.

## A 4K multi-track project through the installed app, 2026-11-08

The benchmark rows above are single-source stage measurements. This is the other
end: a real project with tracks and clips, exported from the installed 0.1.27
app by hand.

Built with the bundled CLI at `/tmp/or-bench/4K Multi.orproj`: canvas
3840×2160, `sequence_frame_rate` 30/1, revision 19 — three tracks and thirteen
clips: `V1` eight 8 s clips (64 s of picture), `V2` four 4 s overlay clips, and a
text track with one 5 s title (`4K Multi Track`). Source media
`/tmp/or-bench/bench4k.mp4` (3840×2160, 8 s, 19,888,977 B).

| Export | Wall time | Output | Frames | Bytes |
|---|---|---|---|---|
| `Highest quality` (project resolution) | **32 s** | `h264` 3840×2160 30/1, 64.000 s | 1,920 | 96,375,559 |
| `Share or upload` (1080p) | completed, not timed | `h264` 1920×1080 30/1, 64.000 s | 1,920 | 61,484,959 |

`/tmp/or-bench/4K Multi native.mp4` SHA-256
`b995b5a418687e5ecb427ca6dd590d949033cca9ce671d629c77b04dbe66b0e8`, status line
`Exported 4K Multi native mp4 • 91.9 MB`, detail
`Encoding with h264_videotoolbox (hardware).` The 1080p file is
`0039957f06269efecfc740c087ee85d28310aa19349cb4957a136e6801864c19`.

So 64 s of 4K across three tracks leaves at **2.0× realtime (~60 fps)** on the
M5, consistent with the 65 fps single-clip 4K row — the extra tracks and the
title do not move the ceiling, because the encoder does.

**The installed bundle disappeared again** between sessions (`/Applications/Opencut
Reinforced.app` was gone while `dist/Opencut-Reinforced-0.1.27-arm64.dmg` still
verified). Reinstalled from that DMG with `hdiutil attach -nobrowse -readonly` +
`ditto` and confirmed `or version` = 0.1.27 before the run. Nothing in
`scripts/build_macos_dmg.sh` removes the installed copy, so the cause is outside
this repository; treat the DMG as the source of truth when the app is missing.

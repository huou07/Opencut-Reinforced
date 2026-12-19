# Complete creative workflow — Assistant showcase, live 3D, matting, beats and regression verification

Last reviewed: 2026-12-19

Scope: closes the open gaps recorded in
[creative-workflow-native-3d-matting-beats.md](./creative-workflow-native-3d-matting-beats.md)
from `b772073f` through `b60a7af8` with `430615b7`, `599387b8` and every working
workflow intact. Artifact root (local review only):
`/home/huou07/or-demo/cinematic-showcase-2026-12-19/`.

## Assistant-led Cinematic Showcase

- **Initial run (retained).** The built desktop app created
  `Cinematic Showcase Assistant Run 1.orproj` through the UI, and the verbatim
  brief (`brief-sent-verbatim.txt`, verified by clipboard readback from the
  composer) was submitted to the Assistant panel with the vision-capable harness
  model. The run reached 342 revisions, 31 media and 228 beat markers across 118
  tool calls before crashing at 13:43:55 (16m33s) during rapid CLI mutations.
  Transcript, tool calls/results, jobs, screenshots, `screen-run1.mp4`, workspace
  and project snapshots are in `evidence/assistant-run1/`.
- **Crash root cause and fix.** `or_viewer_texture`'s `copy_pixels` returned
  `FALSE` whenever no preview frame was ready (common during rapid CLI edits)
  without filling the `GError**` the Flutter Linux embedder requires; the engine
  dereferenced the null `GError->message` in the raster thread (SIGSEGV, core
  backtrace in `evidence/assistant-run1/crash-backtrace.txt`). Every failure path
  now sets a GError and a later missing update re-serves the last retained frame.
  The exact rapid six-command sequence that previously crashed now completes at
  revision 348 with the app alive (`fix-verification.txt`).
- **Visual review defect.** On this host `/` and `/home` are traverse-only for
  the user, so dsh's attachment-store directory fsync failed (`open('/home')`
  EACCES) and `read_image` could not attach images. The installed dsh
  attachment store was patched to ignore EACCES/EPERM when fsyncing ancestors
  (noted in `evidence/assistant-run2/host-read-image-fix.txt`); run 2's
  `read_image` calls returned real image blocks.
- **Corrected rerun (successful).** A new project,
  `Cinematic Showcase Assistant Run 2.orproj`, was created through the desktop
  UI and the same verbatim brief submitted to the Assistant panel. The Assistant
  built the project autonomously and saved rev 1722: 8 tracks, 98 clips, 32
  media (26 local-file sources and 6 live `scene3d` sources), 18 caption clips
  and 10 section markers. OR exported the 186.005 s 1920×1080 30 fps H.264/AAC
  48 kHz stereo file (5580 frames, 193,133,403 bytes) in 967 s
  (15:46:46→16:02:53); audio mean −13.2 dB / max −0.6 dB. Video SHA-256
  `501257a795e0e820402e65693cf1d100550c46c870a0d4dc9bbf3b536d636b5f`,
  project SHA-256
  `2bf4bb7f2fc2f62922e31c9fc9de649985f88dbb5c4034d40894125a1a3cf003`.
  Transcript, tool calls, jobs, screenshots, `screen-run2.mp4` +
  `screen-run2-full.mp4`, workspaces, QA contact sheets and delivery JSON are in
  `evidence/assistant-run2/`. Contact-sheet review confirmed the storyboard:
  OR Assistant opening/UI captures, code-to-cinema, curve editor, red GLB sports
  car on the sunset road with camera side-on→perspective reveal, matted u2netp
  cat and chroma-key cat race, multiple layers, transitions, beat-synced cuts,
  minimal captions (18 cues, every line ≤3 words), audio tracks and the OR
  icon + GitHub URL end card. No hand-finishing was performed; subsequent checks
  used read-only opens and separate scratch projects.

## Native 3D verification

- Live desktop UI added a scene with `sports-car-cc0.glb`, edited object
  rotation/motion speed and camera start/end keyframes/FOV, selected Coral then
  Emerald, previewed a real native PNG, added the scene, updated the linked
  scene, and undid/redid the update; the saved scene JSON carried the chosen
  object/material/light/camera values. A desktop UI export rendered the 26 s
  scratch project with the live 3D clip and matted cat (780 frames,
  1920×1080) and frames were inspected.
- Preview after reopen was broken because normal preview program loading never
  registered the scene folder; `load_program` now remembers the project folder.
  A scratch Scene-Parity project verified preview vs PNG-export parity with
  **0 RGB difference** (640×360, 1 s frame), and the reopened 3D project
  previewed the live scene at the snapped beat without a folder error.
- Transparent full-canvas stills were being sent through the NV12 direct path
  as opaque RGB (white flood); alpha-capable image sources are now excluded
  from that shortcut and composited normally (web preview at 5 s now has black
  corners and mean 28.4 for the logo frame).
- Added schema-18→19 scene media migration/rewrite test, newer-schema refusal
  test, linked-scene relink/undo/redo test and matte-settings round-trip, plus
  the native-panel widget test pinning the generated `or.scene3d/1` JSON.
  `render-frame-time` on this host measured p50 1.6 ms / p95 1.9 ms (budget
  p95 16.7 ms); motion raster p50 52.1 ms; the full showcase export took 967 s
  for 5580 1080p frames while the Assistant UI was busy on software GL.

## Background removal

- Direct OIIA footage tests with both installed models produced clean
  compositing on light, dark and checker backgrounds with fur-edge alpha and no
  visible green fringe. CLI single-frame timings: `u2netp` 529–576 ms;
  `isnet-general` 2776–2896 ms (samples and composites under
  `evidence/matte-verify/samples/`). Both models were also applied through the
  real desktop/web Inspector (model chips, Edge/Feather sliders, Apply, Save).
- **Temporal refinement.** `or_media::matting::refine_temporal` now warps
  previous/next frame cutouts with a coarse multi-block motion estimate and
  blends alpha and edge colour only where mapped source luma and alpha agree;
  near-identical holds skip neighbour inference and identical frames skip the
  pass entirely. On the real 68-frame OIIA export (`u2netp`, 0 edge shift, 0
  feather) versus per-frame raw mattes: static-source edge mean |Δα|
  0.03987→0.03777 (**−5.3%**), moving-edge |Δα| 0.1054→0.10332 (−2.0%),
  near-identical holds unchanged, silhouette mean |Δα| 0.00018. The refined
  68-frame 800×450 PNG export ran in 19 s on the final build.
- **Cache and model lifecycle.** The raw cutout cache is a 160 MiB LRU keyed by
  source URI, decoded-frame content fingerprint, size, model/edge settings and
  the installed model file stamp, so identical stills reuse inference and
  model replacement/removal invalidates entries. `or matte remove` was added;
  removing `isnet-general` made `or matte render` refuse with an actionable
  missing-model message, and `or matte install` restored the verified weights
  (byte/hash check). Four parallel raw CLI frame renders completed without
  error. A raw-cache/refined parity check at 1 s matched preview exactly
  (**0 RGB difference**, 800×450).
- Preview/export parity for 3D and matte both report `rgb_max_abs_diff: 0`.

## Beat detection and beat-aligned editing

- Beat This! remains the evaluated detector (BananaV is only the comparator).
  On the exact "3 Strikes" track (175.96 s): Beat This! found 228 beats, 57
  downbeats at 80.52 BPM, median IBI 0.7452 s (CV 5.83%), downbeat gap median
  2.9806 s, 88.2% of beats within 50 ms of a local flux peak and 2.27× random
  spectral flux; BananaV returned 288 irregular beats (IBI CV 38.3%) at
  107.3 BPM and no downbeats. Waveform overlay and raw analyses are in
  `evidence/beats/`.
- The audio-clip Inspector now exposes the shared BEATS card (and the dropdown
  is expanded to avoid a 35 px overflow). Desktop UI detection added 228
  markers; marker rename, undo/redo and save passed. Scrubbing the lane near
  Beat 19 snapped the playhead to the exact rational marker time 13.496305 s
  (timecode shows 13:14 due truncation) and **Split at playhead** cut the clip
  exactly at that time; undo/redo/save preserved the boundary. The web page
  also detected 228 markers through the Inspector and saved them; the mobile
  viewport showed the markers and played/stepped frames. The served web clip
  parser was fixed to hydrate media facts (`hasAudio`, playback, format,
  animation), which is what made the audio BEATS card reachable.
- New Dart unit tests cover playhead marker snapping and the audio BEATS
  inspector; CLI detect/marker persistence and export timing are covered by the
  workspace/detect tests and the real export.

## Desktop, served web and remote phone

- Built Linux desktop app: project create via New Project, open via Ctrl+O,
  clip selection, 3D panel edit/add/update/preview, matte controls, BEATS
  detection, marker rename, playhead snap + split, undo/redo, save/reopen,
  preview and UI export were driven on the final build. The showcase project
  reopened with 98 clips/8 tracks/30 fps/1920×1080 intact.
- Served web UI (Chromium, 1600×1000): project creation through the command
  palette wrote a host file and switched `/api/session`; opening the scratch
  project, selecting clips, delete/undo/redo and reload persistence worked;
  3D panel loaded a GLB, edited object/camera values, previewed a PNG and
  saved Add/Update; IS-Net background removal applied/saved; BEATS detected
  and saved 228 markers; Assistant session create/rename/delete worked; export
  advanced queued→running→succeeded (780/780 frames). Exact-base save conflict
  against a concurrently open desktop session correctly returned 503.
- Remote phone over WireGuard (`http://10.8.0.1:8737/`, 390×844 touch viewport,
  Chromium mobile emulation): HTTP 200, no horizontal overflow (scroll width
  390), touch taps opened the 3D and Assistant sheets, exposed session controls
  and advanced a frame; screenshots are in `evidence/ui-web/phone-vpn-*.png`.
  No physical handset was attached; this is a mobile-browser emulation over the
  VPN address, not a hardware-phone run.

## Regression, performance and verification lanes

- `scripts/acceptance.sh` on clean `b60a7af8`: **PASS**, with the seven
  documented hosted/device lanes UNVERIFIED (or_render/or_audio/or_ai/
  or_whisper_provider bounded-gate exclusions, platform matrix, release gate,
  packaged installers). Performance budget PASS: render-frame p50 1.6 ms/p95
  1.9 ms, export-throughput 193 frames/s, command p95s 0.003–208 ms,
  project-save p95 15.4 ms, motion raster p50 52.1 ms/p95 55.4 ms, motion
  profile p50 77.9 ms, queue ratio 1.00. Dart formatting/analysis, Flutter
  widget suite (**1579 passed, 6 skipped**), and bounded Linux UI preflight
  passed. Secret scan found no leaks; repository hygiene green.
- `cargo test --workspace --locked`: **PASS** (includes the crates the bounded
  gate leaves unverified). `cargo clippy --workspace --all-targets --locked --
  -D warnings`: **PASS**. `cargo fmt --check`, `cargo format`, lock-file
  resolution (`tools/ffmpeg-link-probe/Cargo.lock` refreshed offline), bindings
  header check, workspace tool tests (16 passed/1 macOS-only skipped), and
  `check-repo.sh` all passed.
- All five project-acceptance builders passed on this host: full production
  (one project every pillar, reopen + one-edit change isolation), cinematic
  (cuts/ramps/freeze/transition/audio), compositing (both RGBA/NV12 layouts),
  audio (long-timeline cue placement, bed continuity, ducking), and code-video
  (four sources become scenes/imports and remain editable). Logs under
  `evidence/tests/projects/`.
- Repairs made while running the full gate: rustfmt/clippy cleanup across
  `or_media`, `or_render`, `or_web`, `or_app_bridge`; removed dead 3D doors
  (`duration_seconds`, `render_scene3d_frame`); added user-facing sentences for
  all new 3D/matting/web refusal codes and reviewed the panic-log temp path;
  mapped the `3d` CLI verb table in the documentation test; updated stale
  decimal-time/media-limit CLI assertions and stale Flutter expectations
  (immediate recovery checkpoint, shared snackbar, 11 px type floor, compact
  project menu, tool-rail key, audio BEATS, mount-drift list); fixed web
  `scene3d` media URI/`timeline.clips` fact hydration.

## Showcase assets and rights

`assets/PROVENANCE.md` records source, SHA-256 and rights status for every raw
asset and the final run (the prior `b772073f` root showcase is archived intact
under `evidence/prior-b772073f-root/`). The exact OIIA cat footage and the exact
"3 Strikes" track were retained unmodified/substituted; popularity or meme
status is not treated as public-domain or licence evidence — both are marked
**local-review-only; do not redistribute**. Model weights remain in the host
store and are not bundled. This artifact is local-only and was never pushed,
tagged, committed or released.

## Honest limits

- Hosted GitHub Actions platform matrix, Android/macOS/Windows lanes, release
  gate and packaged-installer decode checks were not run here.
- Remote mobile was Chromium mobile emulation over the WireGuard address, not a
  physical handset.
- The 3D showcase is a stylized low-poly GLB scene (real GLB/PBR/shadow/camera
  keyframes, not primitive-only); temporal matting is a real but modest filter
  (−5.3% static-edge jitter, −2.0% moving-edge) rather than a full dense
  optical-flow matte.

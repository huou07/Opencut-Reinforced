# Web UI dual showcase — native web client, shared workspace, host/client files, PWA and dual-project showcase

Last reviewed: 2026-12-20

Scope: the 2026-12-20 native web frontend replacing the served Flutter Web client,
the shared desktop/web workspace, host/client file workflows, PWA/low-data
behaviour, branding, measured transfer comparison and the two Assistant-authored
showcase projects on this Debian host. Artifact root (local review only):
`/home/huou07/or-demo/web-ui-dual-showcase-2026-12-19/`.

Baseline: commit `d22016c9`, version `0.1.32`; baseline acceptance log and transfer
metrics are preserved under `evidence/baseline/` (the old Flutter Web frontend was
still being served by the installed app at that point).

**Correction (2026-12-20, later same day):** the native presentation described here
was retired and the original Flutter Web UI was restored and rebuilt, keeping the
shared workspace, host/client upload/download backend, low-data/PWA infrastructure
and the two showcase projects. See
[the restored Flutter Web receipt](restored-flutter-web.md) for the restored build,
before/after Flutter Web screenshots, browser preview/audio evidence, workspace sync,
transfer measurements and remaining limits. The backend/API measurements and
showcase artifacts in this receipt remain valid history.

## Native client replacing Flutter Web

- `crates/or_web/assets/` now holds the whole client: `index.html`, `app.css`,
  ES-module `app.js` plus lazy modules `js/files.js`, `js/assistant.js`,
  `js/export.js`, `js/scene3d.js`, `js/motion.js`, `manifest.webmanifest`, `sw.js`,
  `offline.html` and the canonical OR icon set. No framework/build step.
- `crates/or_web/src/server.rs` serves the embedded native client for `/` and
  `/js/*` **before** any legacy staged Flutter bundle; `/app.js`, `/app.css` and the
  icons/manifest/SW are embedded in the binary. `scripts/run_local_lane.sh` no
  longer builds or stages Flutter Web (`data/web`) in the Linux bundle.
- Desktop Flutter UI is unchanged; only `apps/or_app/lib/shell/app_shell.dart`
  gained a guarded canonical-workspace watcher (clean background tab removal, new
  tab opening, active-tab following and recent-project refresh, cancelled in
  dispose; never closes a dirty tab and never reads its own in-flight write back).

## Verified on this Debian host (real app + Chromium 1248 / Playwright)

- **Desktop ↔ Web workspace** (`/tmp/sync_test.js`, screenshots
  `evidence/web-parity/sync-*.png`): a project created in the browser appeared in
  the running desktop tab strip and became its active project within the watcher
  tick; clicking the desktop tab switched the canonical active project and the
  browser followed via `workspace_changed`. Canonical `tabs.json` shared by both.
- **Native web workflows** (`/tmp/ui_flow.js`, screenshots `evidence/web-parity/flow-*.png`):
  UI new-project dialog, device upload to host (chunked, progress, cancel/retry,
  SHA-256), media import, timeline add/split/undo/redo, save, host export
  (1920x1080 30 fps MP4) and device download, host project/media/export browse,
  duplicate-project upload refusal (`WEB_PROJECT_ALREADY_OPEN`, no overwrite), new
  `.orproj` import opened as a tab, portrait/landscape panels and Assistant panel.
- **3D, motion, text/captions, palette and inspector**
  (`/tmp/feature_test.js`, `/tmp/media_feature_test.js`, `/tmp/matte_snap_probe.js`):
  3D template preview (`480x270` host PNG) and scene add; Motion library 59 assets
  with host preview; text clip add/edit; `.srt` caption preview then
  `timeline.captions.import` track with 2 cues; palette marker; opacity edit and
  undo; host preview-audio `206 audio/wav` during playback (playhead advances);
  keyframe add/edit (`value 120`, `ease_in_out`) and curve canvas; `u2netp`
  background removal changes the host frame (107,011 B matted frame vs 242,414 B
  unmatted; restoring the setting reproduces the exact same SHA-256); Beat This!
  detection added 228 beat markers (57 downbeats).
- **Upload/download hardening** (`/tmp/upload_download_test.js`): 4.2 MB file
  uploaded in 5 chunks with SHA-256 matching the source; cancel removed the host
  session (`404`) and retry completed; invalid media showed
  `UNSUPPORTED_CONTAINER`; the same PNG uploaded twice produced
  `upload-test-4.png` / `upload-test-5.png` (no overwrite); server resume contract
  (`409 WEB_UPLOAD_OFFSET_MISMATCH` with `expected_offset`) continued and completed;
  export download ranges `0-99` + `100-` concatenated to the file SHA-256, with
  `Accept-Ranges`, `ETag` and `If-None-Match → 304`.
- **PWA/offline/reconnect** (`/tmp/offline_kill_test.js`,
  `evidence/web-parity/pwa-offline-host-down.png`, `pwa-reconnected.png`): SW
  registered/activated, shell cache bounded at 19 entries; with the host process
  stopped, reload served the cached shell and showed "You're offline"; restarting
  the host and pressing Reconnect restored the editor and live SSE.
- **PWA headers/cache**: Brotli `app.js` 175,874 → 36,990 bytes, Gzip 39,789
  (`Vary: Accept-Encoding`, immutable for `?v=`, ETag/304); `/api/session` private
  revalidation with ETag/304; IndexedDB `or-web-cache-v1` bounded cache populated
  with frames/thumbnails/waveforms (6 records / 42,782 bytes in the probe) and
  repeat visit served frame/images from cache (0 frame requests, 3 small scene3d
  artifact requests).
- **Low-data bytes** (`evidence/web-transfer/metrics/low-data.json`): preview frame
  `max_width=1280` 41,097 bytes → `640` 14,640 bytes; thumbnail `format=png`
  57,603 bytes → WebP 1,376 bytes → low-data WebP 514 bytes (stats remain correct
  on the real project). Low-data mode uses 640 px frames, low-data thumbnails and
  skips preview-audio prefetch.
- **Branding**: web favicon/Apple/PWA icons, desktop Linux/Android/macOS/Windows
  and Flatpak icons were generated from the mark then in
  `scripts/ui_scenarios/companion-or-logo.svg`. That SVG was in fact the earlier
  placeholder circle, not the owner's OR mark; [the parity
  receipt](web-ui-parity.md) replaces every icon from
  `assets/branding/OR-logo.png` and records the canonical SHA-256.

## Data-transfer comparison (same fixtures, CDP encodedDataLength)

Baseline (Flutter Web, `evidence/baseline/metrics/`) vs native
(`evidence/web-transfer/metrics/`):

| Scenario | Baseline requests / bytes | Native requests / bytes | Cache behaviour (native) |
|---|---|---|---|
| First visit | 30 / 6,706,479 | 36 / 136,407 | shell assets embedded; Brotli |
| Repeat visit | 29 / 5,032,001 | 17 / 8,785 | 3 disk + 4 service-worker hits; no frame refetch |
| Open large project (Measure) | 94 / 1,599,148 | 71 / 614,382 | private API revalidation, AVIF/WebP thumbnails |
| Browse large media list | 96 / 1,601,250 | 68 / 40,588 | lazy virtualized thumbnails |
| Edit and save | 12 / 77,579 | 4 / 32,227 | local rename update + project_saved SSE, no full refetch |
| Upload media | 87 / 662,624 | 12 / 79,643 | media-only refresh, no workspace reload |
| Download export | file 4,525,342 (transfer_bytes 0 recorded) | 2 requests / 4,525,622 for identical 4,525,342-byte Matroska FFV1 export | streaming + Range resume verified separately |
| Reconnect | 2 / 1,051 | 10 / 3,890 | offline banner + automatic workspace refresh on online |
| Low-data frame / thumbnail | Flutter baseline 64,019 B frames | 14,640 B low frame; 514 B low WebP thumb | measured on Measure Project |

The first-visit total is ~49× smaller than the Flutter Web baseline (6,706,479 →
136,407 bytes); repeat visit is 8,785 bytes vs 5,032,001 bytes (the Flutter runtime
no longer downloads `main.dart.js` or CanvasKit). Request counts and transfer totals
are from `Network.loadingFinished` totals recorded by the measurement scripts; raw
JSON is in `evidence/web-transfer/metrics/`.

## Dual showcase projects and final videos (Assistant-authored via the web UI)

Both projects were created as new empty files through the new-project dialog and
built/edited through the real OR Assistant panel in the browser (real ACP `dsh`
harness, `tools/or ... --attach project.web.json`, separate sessions named
"Showcase A — Main" `73622965-b21a-4ad3-b047-b4c2eb53fafd` and "Showcase B — Short"
`5bd32cc7-a667-4519-b934-0764e6131cec`). Transcripts/events/monitor logs are in
`evidence/assistant/A-*` and `B-*` (including the second prompt that replaced the
four UI-slot clips with the fresh captures). Prompt text was sent through the
Assistant composer in the UI; the project files stayed dirty `false` and were saved
at revision 1299 (A) and 1092 (B).

- **Project A — Main** (`projects/Web Dual Showcase A.orproj`): 1920×1080, 30 fps,
  98 clips on 8 tracks, 233 markers (228 Beat This! beat markers incl. 57 downbeats +
  5 slot labels), 25 English captions (≤3 words, single line), 16 real `u2netp`
  background-removal clips, 5 live `scene3d` clips (red GLB sports car scenes +
  brief primitive 3D rocket), new MotionScenes `ship-sail`, `rocket-launch`,
  `curve-editor`, `car-2d`, `sunset-plate`, `waveform`, `fx-sweep` plus slot/ending
  scenes, exact 3 Strikes audio bed 0–186 s (original 0–175.960816 s + own
  extension), content end exactly **186.000 s = 5580 frames**, 0 overlaps.
- **Project B — Short** (`projects/Web Dual Showcase B.orproj`): 1920×1080, 30 fps,
  66 clips on 7 tracks, 84 markers (80 Beat This! beat markers incl. 20 downbeats +
  4 slot labels), 17 English captions (≤3 words, single line), 6 `u2netp` matte
  clips, 1 live `scene3d` red-GLB car scene, independent MotionScenes
  `ship-short`, `rocket-short`, `curve-editor-short`, `car-2d-short`, `warm-plate`,
  `fx-sweep`, `waveform-short` and independent ending, exact 3 Strikes 0–59 s,
  content end exactly **59.000 s = 1770 frames**, 0 overlaps.
- **Captures / UI segments**: recorded from the real native web UI at 1920×1080
  30 fps H.264 in Chromium (`agent-workspace/work/web-dual/captures/`, copied to
  `evidence/captures/`): opening/editor (8 s A / 4 s B), Assistant + two project tabs
  (16 s / 5 s), multi-project switching (20 s / 4 s), and a 390×844 phone viewport
  against the WireGuard address `http://10.8.0.1:8737/` performing a real chunked
  upload to host, browsing host exports and streaming an export back to the device
  (16 s / 7 s, placed in a phone frame with real screen pixels on a dark board);
  plus `ui-curve-editor.mp4` and `ui-audio-beats.mp4` captured for review. The four
  placeholder `UI_SLOT_*` clips in each project were replaced through the Assistant
  with those captures at the same top-track ranges; no placeholder text remains in
  the timeline footage.
- **Exports**: both rendered by OR through the web UI Export dialog
  (`mp4_h264_aac`/quality, encoder `h264_vaapi`), 1920×1080, 30 fps, H.264 + AAC
  48 kHz stereo:
  - `videos/Web Dual Showcase A.mp4` — 5580 frames / video 186.000 s, 172,624,277
    bytes, SHA-256 `5ee522f0a21628ad638cd4a9e0121ce5a18ef976c136200a204db3ce9c372810`.
  - `videos/Web Dual Showcase B.mp4` — 1770 frames / video 59.000 s, 59,292,605
    bytes, SHA-256 `0af8dc733a81f72fa4b866a00db65ef5ac3245f122463213ae6a6a7519246f7a`.
  - During export the host queued one job while the other ran (A queued, B running
    72 s); while A was queued, the browser switched to B, added and undid a marker
    and saved (rev 1089→1091, 66 clips, dirty false), then B's export was queued
    while A ran. The final corrected run (job A
    `dce88555-bb1a-4f4e-9fbe-78d79b13db3f`, job B
    `f33a651f-3b62-43a3-a49b-917395a480de`) ran both and completed in 136 s
    (`evidence/export-dual.log`, `evidence/export-dual-final-result.json`).
- **Audio review**: first renders measured true peaks above 0 dBFS (A +2.5, B +0.4
  dBFS); faders were lowered through OR's `timeline.track.set_state` (A −4 dB on both
  audio tracks; B −2 dB), preserving automation shapes/timing/video, then re-exported.
  Final ffmpeg `ebur128=peak=true`: A **−14.5 LUFS / −3.5 dBFS true peak**; B
  **−12.5 LUFS / −1.4 dBFS true peak**; no clipping. Pre-headroom exports are kept
  under `evidence/pre-headroom-exports/`.
- **Visual review**: contact sheets `evidence/final-A-sheet.png` /
  `evidence/final-B-sheet.png`; ffmpeg `blackdetect` reports only 0.13–0.17 s fades
  at opening/slot boundaries and the planned end fade, no unintended gaps. Exact
  assets verified by SHA-256 against the prepared provenance: OIIA cat
  `8c40d07d…`, 3 Strikes `4ca0b627…`, car GLB `92a9cf47…`, OR logo `0085527a…`.
  Full local provenance is `../PROVENANCE.md` in the artifact root. Project files
  contain all timeline, scene, caption and audio data editably and reference the
  local assets; local-review-only, not published or bundled.
- **Preview/export resource fix**: testing B exposed that the shared decode budget
  (`MACHINE_DECODE_FRAMES = 16`) was sized for one project — each cached video
  session retains two frames and each open project runtime cached four sessions, so
  multi-project preview/export hit `runtime in-flight budget exceeded (limit 16)`.
  Raised the shared decode in-flight bound to 64 (byte ceiling remains 256 MiB) and
  reduced the per-runtime session cache to 2; B then rendered every section and both
  exports completed. Committed with the showcase evidence.

## Verification commands run

- `cargo test -p or_web --locked`: 64 passed, 0 failed (updated embedded-page,
  native-first precedence, artifact cache headers, permitted export roots, command
  id scan and upload tests).
- `cargo test -p or_app_bridge --locked` with FFmpeg 8 library path: all unit +
  web_surface tests passed (test reset disables canonical workspace sync so isolated
  hosts never read the developer's real `tabs.json`).
- `cargo clippy -p or_web -p or_app_bridge --all-targets --locked -- -D warnings`:
  clean. `cargo fmt --all -- --check`: clean.
- Flutter: `flutter analyze --no-pub` clean; `flutter test --concurrency=8 --no-pub`
  **+1579 ~6: All tests passed!**; `flutter build linux --release --no-pub` built the
  desktop bundle (FFmpeg runtime re-staged beside the bridge afterwards).
- `bash scripts/check-repo.sh`: PASS (2160 tracked files before this receipt; docs
  links/routing, whitespace, scripts, licence/claims and dependency boundary).
- `bash scripts/acceptance.sh`: **PROJECT_ACCEPTANCE=PASS** with 9 UNVERIFIED lanes:
  `or_render` tests (not selected; GPU/offscreen hosted-CI), `or_audio` tests (device
  tests not selected here), `or_ai` tests (provider credentials), `or_whisper_provider`
  tests (model download), Flutter widget tests (flutter not on PATH; run separately
  above), Bounded Linux UI preflight (blocked by the gate's clean-tree precondition
  while this receipt and the budget fix were uncommitted; the live desktop app was
  exercised directly), `platform-verification`, `release-gate` and `packaging`
  (GitHub Actions authority). Rust formatting, workspace clippy `-D warnings`,
  lock/binding checks, or_core/or_cli/bridge/ipc/runtime/media tests, performance
  budget, secret scan and source gates all reported PASS; report at
  `.hub/gate-report.json`. None of the unverified lanes is reported as PASS.

## Limits / unverified on this host

- Android, macOS, Windows and packaged-release lanes remain hosted-CI authority and
  were not run here; phone behaviour was verified in Chromium with a 390x844 mobile
  viewport against the WireGuard address `10.8.0.1:8737`, not on physical phone
  hardware.
- Real device camera/audio and physical VPN interruption were simulated by host
  process stop and Chromium offline mode, not a physical VPN link.
- The showcase videos are local-review-only; the OIIA cat and "3 Strikes" assets are
  not redistributed. No push, PR, tag or release was made (local only).

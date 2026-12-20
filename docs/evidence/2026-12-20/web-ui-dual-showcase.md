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
  and Flatpak icons were generated from the canonical OR mark
  `scripts/ui_scenarios/companion-or-logo.svg` (SHA-256 of generated icon viewed
  and compared; `crates/or_web/assets/icons/icon-512.png` shows the OR circle/mark,
  not Flutter's default).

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
| Reconnect | 2 / 1,051 | 1 / 3,890 | offline banner + automatic workspace refresh on online |
| Low-data frame / thumbnail | Flutter baseline 64,019 B frames | 14,640 B low frame; 514 B low WebP thumb | measured on Measure Project |

The first-visit total is ~49× smaller than the Flutter Web baseline (6,706,479 →
136,407 bytes); repeat visit is 8,785 bytes vs 5,032,001 bytes (the Flutter runtime
no longer downloads `main.dart.js` or CanvasKit). Request counts and transfer totals
are from `Network.loadingFinished` totals recorded by the measurement scripts; raw
JSON is in `evidence/web-transfer/metrics/`.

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
- `bash scripts/check-repo.sh` after this receipt: see final run in the session;
  link/routing gates require this file and the month index entry.

## Limits / unverified on this host

- Android, macOS, Windows and packaged-release lanes remain hosted-CI authority and
  were not run here; phone behaviour was verified in Chromium with a 390x844 mobile
  viewport against the WireGuard/LAN address, not on physical phone hardware.
- Real device camera/audio and physical VPN interruption were simulated by host
  process stop and Chromium offline mode, not a physical VPN link.
- The showcase videos are local-review-only; the OIIA cat and "3 Strikes" assets are
  not redistributed.

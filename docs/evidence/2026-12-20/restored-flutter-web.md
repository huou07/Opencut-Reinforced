# Restored Flutter Web UI — original app rebuilt, new host/device files, PWA and shared workspace

Last reviewed: 2026-12-20

Scope: the 2026-12-20 restoration that retired the handwritten native web client and
rebuilt the original Flutter application at `d22016c9` as the served Web UI, while
keeping the shared workspace, host/client upload/download backend, low-data/PWA
infrastructure, showcase projects and Assistant sessions. Host: Debian amd64
(`huou07`), Flutter 3.47.5 at `/home/huou07/or-build/flutter`, Chromium 1248 through
Playwright; the live host was `or_app` released from
`apps/or_app/build/linux/x64/release/bundle` serving `data/web` on
`0.0.0.0:8737`.

Base commit: `adc63b06` (the native-client parity commit). Baseline Flutter Web
source: `d22016c9`, built in a detached worktree at `d22016c9` with the same Flutter
SDK and served through a streaming proxy in front of the same host API for the
before/after captures. The desktop window was rebuilt from the same Flutter source;
its visible layout and controls are unchanged (no Files entries outside the Web
surface).

## What was restored and retired

- **One authoritative editor UI.** `crates/or_web` no longer embeds
  `crates/or_web/assets/` (`app.js`, `app.css`, the hand-written modules and native
  PWA files). There is no fallback HTML editor: `WebServer` serves the staged
  Flutter Web build from `data/web` only, and answers 404 at `/` when no build is
  staged. Every `/api/*` route kept from the native-client work remains.
- **Original Flutter application.** The full `apps/or_app` widget tree is served:
  Home, project tabs, editor tool panels, Media library, Viewer/preview transport,
  timeline/tracks/clips, Inspector, MotionScene/Motion library, 3D scene panel,
  Assistant panel (the host's persisted `Session 1` was visible), Export sheet,
  dialogs, menus and the original desktop/compact-landscape/touch-portrait layouts.
  The only Web-only additions are a Flutter `Host & device` destination using the
  existing OR page/panel widgets, Web-only Home/top-bar/menu entries, and a Web-only
  low-data switch in Settings → Editor.
- **Web workspace sync.** `HostRecentProjectStore` reads the host's canonical
  `/api/projects/recent` list instead of a browser-side recent index. During browser
  session restore, already-open host tabs are adopted with their host
  `project_instance_id` without activating them, so restoring tabs no longer moves
  the canonical active pointer while dialogs are open. The page listens to
  `/api/events` `workspace_changed` and reloads tabs/recent; the desktop window and
  the browser follow each other's active tab.
- **Host storage vs this device.** A Web-only Flutter screen names both sides and
  browses host projects, media and exports within the permitted roots. Device files
  are selected through a browser file picker (multi-file, `.orproj` routed to normal
  project validation, media to the host importer) and upload through resumable
  `/api/uploads/start` → `PUT /chunk?offset=` → `finish` with progress, cancel,
  retry, size and SHA-256 verification. Host exports/media download through progress,
  cancel/retry and HTTP Range resume to the browser device. Desktop never shows
  these controls.
- **PWA, compression and low-data.** The staged Flutter web build uses a custom
  `flutter_bootstrap.js`, `manifest.json` and `sw.js`:
  - `sw.js` precaches the Flutter shell (index, bootstrap, `main.dart.js`, local
    CanvasKit JS/wasm, Flutter assets, manifest, icons, offline page), keeps a
    bounded `or-flutter-shell-*` cache, never caches `/api/` or media/exports, and
    serves the cached shell offline; reconnect restores the host workspace.
  - The server adds Brotli with Gzip fallback for text assets **and `.wasm`**
    (CanvasKit Chromium wasm 5.4 MB → 1,854,343 bytes over the wire), ETag /
    `If-None-Match` 304, `no-cache, must-revalidate` for shell files and immutable
    caching for versioned `?v=` URLs.
  - Low-data mode (persisted in `localStorage` `or.lowData`) requests 640 px preview
    frames (`max_width=640&low_data=1`), WebP low-data thumbnails
    (`format=webp&low_data=1`, server answered `image/webp`) and skips audio
    prefetch. A bounded IndexedDB cache `or-web-cache-v1` stores preview frames and
    image artifacts (256 entries / 24 MiB normally, 64 / 8 MiB in low-data; measured
    44 entries after a low-data session).
- **Branding.** All icons were regenerated from the supplied
  `$HOME/i send you/OR-logo.png` (byte-identical to `assets/branding/OR-logo.png`,
  RGBA 729×496) by `scripts/generate_brand_icons.py`: Flutter Web favicon and PWA
  icons (`Icon-192/512`, maskable, apple-touch, favicon-16/32), Linux/macOS/Windows/
  Android packaging and Flatpak icons, plus the scenario SVG. The generated icons were
  visually inspected; the browser/PWA manifest references the regenerated set.

## Preview and audio evidence

Instrumented Chromium (`HTMLMediaElement.prototype.play` hook plus network capture)
against the restored page, with default autoplay policy (no override) and real mouse
clicks:

| Check | Result |
|---|---|
| Play at 23.471 s | `/api/preview/state` advanced to 25.751 s; frames requested; audio element `play-ok`, `playing`, `currentTime=2.56`, `duration=10`, `readyState=4`, zero errors |
| Audio stream | `/api/preview/audio` responses `206`, `audio/wav`; `start_numerator=1104002/48000` |
| Pause | state `playing=false`; audio element paused and stopped |
| Next frame | position 26.0128 s → 26.0333 s (+1/30 s) |
| Previous frame | position 26.0333 s → 26.0 s |
| Back 5 s | position 26.0 s → 21.0 s |
| Resume after seek | position 21.0 s → 22.573 s; audio stream restarted at 21 s and element played |
| After page reload / reconnect | preview rendered and audio played again; VPN `10.8.0.1:8737` run repeated play/seek/step with frames and 206 WAV |
| Representative formats | Showcase project's encoded video frames, PCM/WAV preview audio, still images, 3D scene frame, Motion text clips rendered in the restored UI |

Evidence: [localhost preview/audio result](restored-flutter-web/preview-audio-localhost.json),
[VPN preview/audio result](restored-flutter-web/preview-audio-vpn.json),
[playing screenshot](restored-flutter-web/preview-audio-playing.png).

## Host/device files and workspace evidence

- **Range download:** a 5,000,000-byte host export fixture downloaded to the client in
  two Range requests with progress dialog; the saved bytes matched the host file's
  SHA-256. The same dialog is used for host media and export receipts.
- **Resumable upload:** `Icon-192.png` selected on the device uploaded
  `start/PUT/finish` → 200, SHA-256 verified, imported into the active host project
  (host media count/path confirmed). A 6,469,896-byte WAV with network throttling
  cancelled during upload, retried, resumed/restarted from a fresh session after
  cancel removal, uploaded in 7 chunks, verified and imported.
- **Project upload and refusal:** a new `.orproj` uploaded through normal validation,
  was written beside the active project and opened as a new tab (`Uploaded Via
  Flutter Web`). Re-uploading an already-open project returned `409
  WEB_PROJECT_ALREADY_OPEN` and displayed the host code plus sentence; the client no
  longer retries chunks after a finish refusal (root cause fixed and covered by
  `test/web_upload_test.dart`).
- **Shared workspace:** with the desktop window and a browser page open, clicking tab
  B in the browser made the canonical workspace active B and the desktop window
  followed; clicking tab A in the desktop window made the canonical active A and the
  browser page followed (verified by `/api/session` and top-bar semantics, with
  screenshots of both windows). Recovery checkpoints from the preserved project state
  were not discarded; the browser used the normal recovery dialog Cancel path.
- **Low-data / IndexedDB:** toggling Settings → Editor → Low-data mode stored
  `or.lowData=1`; after reload frames requested `max_width=640&low_data=1`, media
  artifacts requested `format=webp&low_data=1` and returned `image/webp`, and
  IndexedDB reported 44 cached entries.
- **PWA:** service worker registered, activated and controlled the page with 32 cache
  entries; offline reload mounted the cached Flutter shell (no network), and online
  reload reconnected and restored the editor. `/api/` requests were never stored in
  the shell cache.

Evidence: [files flow JSON](restored-flutter-web/files-flow.json),
[upload/cancel/retry JSON](restored-flutter-web/upload-project-cancel.json),
[workspace sync JSON](restored-flutter-web/workspace-sync.json),
[low-data JSON](restored-flutter-web/lowdata.json),
[PWA JSON](restored-flutter-web/pwa-result.json), screenshots:
[files desktop](restored-flutter-web/restored-files-desktop-1440x900.png),
[files portrait](restored-flutter-web/restored-files-portrait-390x844.png),
[download dialog](restored-flutter-web/files-download-dialog.png),
[low-data settings](restored-flutter-web/settings-lowdata-on.png),
[offline shell](restored-flutter-web/pwa-offline-shell.png),
[reconnected](restored-flutter-web/pwa-reconnected.png).

## Visual comparison (original Flutter baseline `d22016c9` vs restored)

The original baseline Flutter Web build was served against the same host API and
captured at the six required viewports, plus Home; the restored build was captured
at the same sizes and the same state. The editor layouts, panel proportions, tool
dock, timeline, viewer, inspector, compact landscape and touch-portrait navigation
match the baseline; the restored editor differs only by the new Web-only Files icon
in the top bar, and Home by the Web-only Files quick action/navigation entry. The
`Files & devices` screen, Assistant, Motion library, 3D scene and Export sheet were
also captured from the restored build.

| Viewport | Baseline Flutter Web | Restored Flutter Web |
|---|---|---|
| 1440×900 editor | [baseline](restored-flutter-web/baseline-editor-desktop-1440x900.png) | [restored](restored-flutter-web/restored-editor-desktop-1440x900.png) |
| 1280×800 editor | [baseline](restored-flutter-web/baseline-editor-desktop-1280x800.png) | [restored](restored-flutter-web/restored-editor-desktop-1280x800.png) |
| 844×390 compact landscape | [baseline](restored-flutter-web/baseline-editor-landscape-844x390.png) | [restored](restored-flutter-web/restored-editor-landscape-844x390.png) |
| 390×844 portrait | [baseline](restored-flutter-web/baseline-editor-portrait-390x844.png) | [restored](restored-flutter-web/restored-editor-portrait-390x844.png) |
| 360×800 portrait | [baseline](restored-flutter-web/baseline-editor-portrait-360x800.png) | [restored](restored-flutter-web/restored-editor-portrait-360x800.png) |
| 412×915 portrait | [baseline](restored-flutter-web/baseline-editor-portrait-412x915.png) | [restored](restored-flutter-web/restored-editor-portrait-412x915.png) |
| Home 1440×900 | [baseline](restored-flutter-web/baseline-home-desktop-1440x900.png) | [restored](restored-flutter-web/restored-home-desktop-1440x900.png) |
| Home 390×844 | [baseline](restored-flutter-web/baseline-home-portrait-390x844.png) | [restored](restored-flutter-web/restored-home-portrait-390x844.png) |

Additional restored screens:
[Assistant](restored-flutter-web/restored-assistant-desktop-1440x900.png),
[Motion library](restored-flutter-web/restored-motion-desktop-1440x900.png),
[3D scene](restored-flutter-web/restored-3d-desktop-1440x900.png),
[Export](restored-flutter-web/restored-export-desktop-1440x900.png),
[low-data editor](restored-flutter-web/editor-lowdata.png).
Desktop unchanged:
[desktop window](restored-flutter-web/desktop-unchanged.png).

## Transfer measurements (honest comparison)

Measured with Chromium CDP `Network.loadingFinished` on the restored bundle over
localhost against Showcase A (fresh context, service workers blocked so shell bytes
are the real wire bytes; Brotli/Gzip + ETag):

| Visit / workflow | Restored Flutter Web | Original Flutter baseline (`d22016c9`, CDN CanvasKit, uncompressed shell) | Retired native client (measured in [parity receipt](web-ui-parity.md)) |
|---|---:|---:|---:|
| First visit, full Showcase A | 5,694,893 B total: 3,724,541 B shell + 1,970,352 B API (96 requests) | 6,706,479 B first visit in the dual-showcase baseline | 136,407 B first visit |
| Repeat visit (reload) | 649,499 B total: 1,015 B shell (304/cache) + 648,484 B API (74 requests) | 5,032,001 B repeat in the dual-showcase baseline | 8,785 B repeat |
| Edit + save (temp project, add video track + Ctrl+S) | 8,818 B, 15 API requests | not measured separately; same Flutter editor API | 32,227 B, 4 requests |

Shell breakdown on first visit: `main.dart.js` 1,252,448 B (Brotli), local CanvasKit
Chromium wasm 1,854,343 B (Brotli, was 5.4 MB uncompressed before adding `.wasm`
compression), CanvasKit JS 26,704 B, local Flutter fonts/assets, `flutter_bootstrap.js`
5,086 B, and a 382,800 B Noto fallback font fetched by the Flutter engine from
`fonts.gstatic.com` (engine default; see Limits). The restored Flutter shell is
therefore genuinely larger than the retired 45 KB/10 KB native JS/CSS shell; the
task's priority is the faithful, working editor, and the restored bundle is ~16%
smaller than the original CDN-based Flutter baseline on first visit and ~87% smaller
on repeat because the shell is compressed, locally served and cache-revalidated.
The PWA service worker additionally caches the shell for offline reloads.
Evidence: [first visit](restored-flutter-web/first-visit.json),
[repeat](restored-flutter-web/repeat-visit.json),
[edit/save](restored-flutter-web/edit-save.json).

## Tests and gates run

- `cargo fmt --all -- --check`: pass.
- `cargo clippy -p or_web -p or_app_bridge --all-targets --locked -- -D warnings`:
  pass.
- `cargo test -p or_web --locked`: 65 passed, 0 failed (includes staged Flutter
  bundle serving/compression/ETag, no-fallback 404, upload/host-browse/download,
  preview relay, and canonical Web icons checked against the Flutter Web set).
- `cargo test -p or_app_bridge --test web_surface --locked` with the pinned FFmpeg
  library path: 9 passed (including no staged bundle ⇒ 404 at `/` and API health).
- `flutter analyze --no-pub` (in `apps/or_app`): no issues.
- `flutter test --concurrency=8 --no-pub` (in `apps/or_app`): 1,582 passed, 6
  skipped, all tests passed (includes the new `test/web_upload_test.dart` covering
  chunking, resume, duplicate refusal, cancel and integrity failure).
- `scripts/run_browser_lanes.sh` with Chromium: all 5 browser test files passed
  (10 tests): canary, editor settings, host recent projects, session store,
  WebSurfaceTransport.
- `flutter build web --release --no-pub --no-web-resources-cdn`: pass (local
  CanvasKit; custom bootstrap/service worker staged).
- `flutter build linux --release --no-pub`: pass (desktop bundle rebuilt; FFmpeg
  runtime and Flutter Web bundle staged again afterwards).
- `scripts/acceptance.sh` (Flutter and Chromium on PATH): **`PROJECT_ACCEPTANCE=PASS`
  with 7 UNVERIFIED lanes** (`or_render`, `or_audio`, `or_ai`,
  `or_whisper_provider`, `platform-verification`, `release-gate`, `packaging` —
  hosted-CI/owner lanes). Selected lanes passed: repository hygiene (2,259 tracked
  files), lock files, Rust fmt/clippy, `or_core`+`or_cli` tests, bridge/IPC/runtime
  tests, media probe/artifact/media-crate lanes, performance budget, Dart format
  (492 files, 0 changed), Dart analysis, Flutter widget tests, bounded Linux UI
  preflight under Xvfb (built debug bundle, all passed), and pinned gitleaks 8.30.1
  (3,189 commits scanned, no leaks found; evidence JSON cache-key strings were
  redacted after the first scan flagged `key=<hex>` query parameters).
- Live browser verification over `127.0.0.1:8737` and WireGuard `10.8.0.1:8737`
  (Chromium 1248 / Playwright): boot, editor, preview frames, audio playback/pause/
  seek/frame stepping, Files host/device, uploads (including cancel/retry and
  project import), range download + SHA-256, low-data/IndexedDB, PWA offline/
  reconnect, workspace sync with the real desktop window, desktop unchanged capture.

## Preview smoothness follow-up (same day)

After the restoration receipt, playback was still choppy on the served page. The
follow-up fixed the causes end to end:

- `PreviewRuntime.tick` moved off `GET /api/preview/state` onto a separate
  `POST /api/preview/tick`; the state route is now a ~1.6 ms read (`HostFrameRelay::state`
  no longer renders), while the page drives one background tick and coalesces one
  still request at a time (latest wins).
- Stills are requested at the viewer's laid-out width (clamped 320–1280, 640 in
  low-data mode) instead of 1920 px: PNG payloads dropped from ~267 KB to ~33–80 KB;
  the IndexedDB frame cache is skipped during playback and keyed without the transient
  frame sequence when paused.
- Repeated cached state objects no longer call `setState`/notify every 16 ms; state
  reads use a 12 ms floor so cheap polls are not skipped.
- Timeline playhead updates are isolated: one transformed `RepaintBoundary` overlay
  across lanes, static lane clip/grid layers behind `RepaintBoundary`, a static ruler
  painter and small transformed ruler/handle layers; clips/tracks/markers no longer
  rebuild or repaint each frame.
- `or_media` matting uses up to 8 ONNX intra threads (u2netp inference measured
  207 ms → ~103 ms); `u2netp` segments at 95 s remain ~0.7 s/frame (3 neural
  inferences + full-res matting), so AI-matting playback is still host-inference bound.

Measured with Chromium WebGL (SwiftShader) at fixed 20 s: ~25–28 fps render
sequence advance (target 30 fps), tick average ~17 ms, state ~1.6 ms, rAF 60 fps,
0–2 long tasks/5 s; default headless CanvasKit CPU fallback also improved from ~13
to ~23 fps because the full-surface `createImageBitmap` fallback is no longer
triggered every frame. Preview/audio interaction re-verified after the change:
play/pause/seek/frame step and 206 WAV audio playback still pass. Tests updated:
Flutter 1,584 passed / 6 skipped; browser lanes 10 passed; `or_web` 65 passed;
`or_app_bridge --test web_surface` 9 passed; `or_media` matting 4 passed; fmt, clippy
and repository hygiene passed.

## Limits / not verified

- No physical Android phone was available; phone-sized browser tests were Chromium
  viewport emulation (390×844, 360×800, 412×915, 844×390) and Chromium ran over the
  WireGuard address, not a separate device.
- Audio was verified by the real `HTMLAudioElement` play promise/state,
  `currentTime` advancement and served 206 WAV bytes in headless Chromium, not by
  listening to physical speakers.
- The browser interaction matrix exercised preview/audio/seek/step, Files upload/
  download/cancel/retry, project import, low-data, PWA and workspace sync; full
  split/trim/undo/redo, MotionScene curves and 3D editing operations are covered by
  the 1,582-widget Flutter suite and the panels were opened/captured, not driven
  exhaustively one-by-one in Chromium.
- The whole VM suite under `flutter test --platform chrome` is not a supported lane
  (pre-existing native RUST-bridge `BigInt`/FFI files fail to compile for web); the
  repository's 10 declared browser lanes all pass.
- The external 382,800 B Noto fallback font request from `fonts.gstatic.com` is
  Flutter engine default; the offline PWA test booted the shell with local Roboto/
  MaterialIcons, but non-Latin glyph fallback is not vendored.
- macOS/Windows/Android native packaging and their CI lanes were not run on this
  Debian host; icon generation for them was regenerated and the Web/desktop Linux
  build and browser workflows were verified.

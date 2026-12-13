# The browser serves the window, and playback runs through its poll

**Date:** 2026-12-13
**Host:** Debian 13 (Linux), Xvfb `:98`, headless Chromium (`/usr/bin/chromium`,
SwiftShader), Flutter 3.47.5, crate version 0.1.32, tree at `20acfa6e` plus the
changes below.
**Scope:** S1 of [remote-web-shares-the-window](../../architecture/remote-web-shares-the-window.md)
— the embedded server now serves the Flutter web build, the browser drives the
host's own project through the shared gateway, and three defects between "it
compiles for web" and "it plays" are closed with measurements.

## What changed

| Piece | Path | Why |
|---|---|---|
| Serve a staged build beside the executable | `crates/or_web/src/server.rs` | `WebServerConfig` grew `bundle: Option<PathBuf>`; with a staged build, `/`, `/index.html`, `/app.css` and `/app.js` only appear when no build is staged, and every other GET falls back to a file in the bundle (percent-decoded, traversal refused). Static files carry `Cache-Control: no-cache` for html/js/json, `max-age=3600` otherwise |
| Content types for a real build | `crates/or_web/src/http.rs` | `wasm`, `mjs`, maps, `otf`/`ttf`/`woff`/`woff2`, `tif`/`tiff`, `exr`; a route's own `Cache-Control` now wins over the blanket `no-store` |
| Staging step | `scripts/stage_web_bundle.sh` | copies `apps/or_app/build/web` to `<desktop bundle>/data/web`, refuses a build without `index.html`/`main.dart.js`, warns when `canvaskit` is absent |
| Host path in the session | `crates/or_ipc/src/live_host.rs`, `crates/or_web/src/server.rs` | `SharedProjectHost::project_path()`; `/api/session` now carries `path`, so the browser's tab knows which project it is attached to |
| Poll drives playback | `crates/or_app_bridge/src/api/web_surface.rs` | `HostFrameRelay::state()` ticks the runtime before reading the snapshot; `frame_png` seeks only when the transport is paused |
| Same host, browser-safe | `apps/or_app/lib/{project/project_file_picker,shell/platform_menus,assistant/assistant_settings,screens/recent_projects_list,project/export_profile,support/host_platform,screens/editor_viewer_panel,shell/session_store_factory_web}.dart` | `kIsWeb` guards for the picker, macOS menus and `Platform.environment`; the web session store attaches to the host's open project (path from `/api/session`); the viewer retries a still once after 250 ms |

## Measured, hand-driven against `http://127.0.0.1:8737/`

The staged build is 48 MB (`canvaskit` 37 MB, served locally). The page title is
the window's own, the media library lists both `or-demo` clips, the timeline draws
V1/A1 with two clips, and the transport opens the same frame-rate menu (23.976,
24, 25, 30, 50, 60, Remove). Choosing **30 fps** moved the host to revision 7 with
dirty state and the sequence panel read `Sequence frame rate 30 fps`.

| Check | Command or route | Result |
|---|---|---|
| Playback runs in real time | `POST /api/preview/transport {"action":"play"}`, then `GET /api/preview/state` every 0.8 s | positions 33 793/48 000, 73 729/48 000, 37 547/16 000, 151 553/48 000 = 0.704 s → 3.157 s; `playing: true` throughout |
| Frames reach the page while playing | the viewer's `/api/preview/frame` requests | 40 frames served over the 3.0 s window (~13 fps at `max_width=1280`), one startup 409 (`WEB_PREVIEW_NOT_READY`) retried by the viewer |
| Paused playhead is still | pause, then read twice 1.2 s apart | 66 859/16 000 both times, `playing: false` |
| Frame-accurate stepping at 30 fps | `Next frame` / `Previous frame` | 4.1787 s → 4.2000 s (snap to frame 126, +21 ms) → 4.1667 s |
| The picture is the project's | `sha1` of `/api/preview/frame?max_width=640` at 0 s and 1 s | `8706e467ee05` vs `c6cc6d16725d` — different frames |
| Undo and save reach the host | `Ctrl+Z`, `Ctrl+S` in the browser | dirty `true` → `false` after undo; save is a no-op on a clean project, as in the window |
| The VPN address answers | `curl http://10.8.0.1:8737/api/session` inside the host | same JSON as `127.0.0.1` |

## The three defects this closed

1. **Playback froze at the seek position.** The page's play request succeeded
   (`playing: true` in the answer) and the playhead never moved. Two causes: every
   still request called `PreviewRuntime::seek`, which stops the transport, and
   nothing ticked the runtime because the page has no render texture. The state
   route now ticks and the frame route stops seeking while the transport runs.
2. **`flutter build linux` deletes `data/web`.** The desktop build rewrites the
   bundle directory, so a staged browser build disappears and the next launch
   serves the legacy page at `/` while `data/web` is simply gone. Staging must run
   after every desktop build and before packaging; this cost one full
   rebuild-and-restart round to find and is why the staging script exists.
3. **A killed host blocks the next launch on recovery.** Killing the app with an
   unsaved edit leaves `.demo.orproj.or-recovery`, and the next start waits on the
   recovery dialog instead of opening the project, so the web port never opens.
   `or recovery discard --file <path>` clears it; a graceful quit does not leave
   one.

## What this does not yet prove

- **Import and export destinations.** Both are host facts (a host path, a host
  folder). The browser has no picker for either yet; the decision is still open in
  the architecture document: upload bytes, or pick on the host.
- **Gateway coverage.** 50 of the 152 `ProjectGateway` names are absent from
  `RemoteProjectGateway` (`startExport`, `importMedia`, transcription, composition,
  thumbnails/waveforms, recovery, presets). A screen that calls one of them fails in
  the browser; none of those paths is counted as working here.
- **Still-frame cost.** A 1280-wide PNG per request is ~253 KB; 13 fps is ~3.3 MB/s
  of tab traffic and it is the reason playback is not yet priced as "free" over a
  VPN. JPEG or a multipart stream is the next measurement, not yet taken.
- **Build shape.** This build is `-O0 --source-maps` for debugging and must not be
  the shipped one.

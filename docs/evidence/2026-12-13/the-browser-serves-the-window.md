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

## Export, from the browser to a file on the host (same day, later slice)

The export job already lived in the host process and was reachable through the
application contract — `{"kind":"export","request":{"operation":"start","request":{…}}}`
on `/api/export/start`, answered with `{"kind":"export","result":{succeeded,…,job:{…}}}`.
What was missing was the page's side: `RemoteProjectGateway.startExport` did not exist,
the browser had no destination, and nothing served the finished file back.

| Piece | Where | Why |
|---|---|---|
| `startExport` over the application contract | `apps/or_app/lib/project/remote_project_gateway.dart` | the same double-tagged envelope the status/cancel methods already spoke; the host encodes, the page names where |
| A browser picker | `apps/or_app/lib/project/web_export_picker.dart` (selected for web in `project_file_picker.dart:869`) | `supportsExport` is true and the destination is the project's own folder on the host; publish/discard are no-ops because the host already wrote the file |
| Download route | `crates/or_web/src/server.rs` (`/api/export/download`) | serves a destination the surface started an export for, and only that; the list is bounded to 16 and the response carries `Content-Disposition: attachment` |
| Download action | `apps/or_app/lib/shell/app_shell.dart` `_showExportReceipt` | on web the receipt's action is **Download** (the desktop's "reveal in folder" has no page equivalent); the URL is `/api/export/download?path=…` |
| Web-aware copy | `app_shell.dart:6448` | the dialog promised "Next you choose where to save the file"; on web the file is written beside the project and the receipt downloads it |
| Two web failures removed | `app_shell.dart` | `Platform.pathSeparator` throws inside the receipt on web (`dart:io` stub), which silently swallowed the receipt; and the delivery-memory write goes through `path_provider`, which has no page implementation. Both are skipped on web now |

Measured, hand-driven, with the host at revision 9 and the demo project (5 s,
720p, 30 fps chosen in the browser's frame-rate dialog):

| Check | Result |
|---|---|
| Export started from the File menu in the browser | `POST /api/export/start` → `Export queued`; two status polls later `state: succeeded`, detail `Encoding with h264_vaapi (hardware) — h264_nvenc: the device this encoder needs did not open.` |
| The host wrote the file | `/home/huou07/or-demo/Demo.mp4`, 6 576 755 bytes |
| The receipt appeared | `Exported Demo.mp4 This delivery is already this render byte for byte, so nothing was encoded again.` with a **Download** action, ~0.5 s after the success poll |
| Download through the page | Chromium download event saved 6 576 755 bytes; `cmp` says identical to the host's file |
| The route answers only this surface's exports | `GET /api/export/download?path=/home/huou07/or-demo/Demo.mp4` → 200, `video/mp4`; the same route with `/etc/passwd` → 403 `WEB_EXPORT_NOT_STARTED` |
| The destination is on the host | the browser chose none; `WebExportPicker.saveExportPath` answered `/home/huou07/or-demo/Demo.mp4` from `/api/session`'s path |

What remains for exports: a PNG-sequence destination on a host that has no project
path (the picker answers null and the export does not start), a chosen-name dialog
for people who want a different file name, and the still-open question of whether
large deliveries should stream rather than be read into memory by the route.

## Importing media from the browser (same day, after export)

The window's import is a host path plus a probe; a page has neither. `importMedia` was
among the 50 gateway methods that threw, so the page's Import button did not exist
(`supportsMediaImport` was false) — a browser could edit a project it could never feed.

The import now goes through the window's own importer rather than a second pipeline:

| Piece | Where | Why |
|---|---|---|
| `MediaImportHandler` trait + `MediaImportOutcome` | `crates/or_web/src/server.rs` | the only door from an HTTP route back into the application crate, which owns the probe, the catalogue asset and the revision-checked `media.add` |
| `POST /api/media/import` (`{"path": …}`) | `crates/or_web/src/server.rs` | answers the host's own `error_code` and sentence, so a page and a window refuse a file identically |
| `POST /api/media/upload?name=…` (raw body) | `crates/or_web/src/server.rs` | the body is streamed to disk, not buffered: `MAX_UPLOAD_BYTES` is 8 GiB, distinct from the 8 MiB JSON body cap. The file is removed when the importer refuses it |
| `SurfaceMediaImport` | `crates/or_app_bridge/src/api/web_surface.rs` | runs `prepare_import_source` + `CommandEnvelope::add_media` on the shared host; writes uploads to `<project dir>/imports/<name>` with a numeric suffix on collision |
| `importUploadedMedia` + `postBytes` | `apps/or_app/lib/project/remote_project_gateway.dart`, `web_surface_transport.dart` | the bytes ride the page's fetch; the revision is then read from `project.summary`, not inferred from the upload |
| Browser file dialog | `apps/or_app/lib/support/browser_file_picker_{stub,web}.dart` | `input[type=file]` created per call; cancel is detected on window focus |
| Web import flow | `apps/or_app/lib/shell/app_shell.dart` `_importMediaFromBrowser` | same `_runProjectAction`, same busy flag and failure mapping as a desktop import; folder import answers "imported in the desktop app" |
| `supportsMediaImport` | `apps/or_app/lib/project/web_export_picker.dart` | true on web, because the shell's web branch replaces the path picker |

Measured against the running host (Demo project, revision 9 at the start):

| Check | Result |
|---|---|
| Upload through the route | 825 222-byte `long720_h264_aac.mp4` → `{"succeeded":true}`; file at `/home/huou07/or-demo/imports/long720_h264_aac.mp4`; `media.list` gained an item at that path |
| A second upload | revision 9 → 10; `imports/tiny_h264_aac.mp4` written |
| The page's own dialog | command palette → `Import Media…` → file dialog chose a PNG; `POST /api/media/upload?name=thumbnail.png` → 200; media count 5 → 6 in the shell's semantics label (`… Demo Unsaved 5 items …`) and revision 11 → 12 |
| Undo after the import | `Ctrl+Z` in the page: media count 6 → 5, revision 12 → 13 — the import is an ordinary undoable command, not a side effect |
| The upload is streamed | `crates/or_web/tests/server.rs` sends a 300 000-byte body and asserts the written file is byte-identical; a refused import leaves no file |
| A route with no importer | 503 `WEB_IMPORT_UNSUPPORTED` |

Limits kept on purpose: no folder import from a browser, no drag-and-drop of OS files
onto the page yet, and a cancelled dialog shows nothing rather than an error. The
remaining unrouted methods are still listed in
`docs/architecture/remote-web-shares-the-window.md`.

## Project interchange leaves the editor (same day, after import)

OTIO was a CLI-only capability: `or project export-otio` wrote it, and no window or
page could. The conversion was already in `or_core::export_otio`, so the work was
one host method and one surface each, not a second writer.

| Piece | Where | Why |
|---|---|---|
| `SharedProjectHost::export_otio` | `crates/or_ipc/src/live_host.rs` | walks the live document and answers `OtioExport`; the browser route and the bridge call the same method |
| `ProjectHostHandle::export_otio` | `crates/or_app_bridge/src/api/project.rs` | exposes the result to Flutter as `ProjectOtioExportView` (`json`, `clips`, `gaps`, `complete`, `skipped`) |
| `POST /api/otio/export` | `crates/or_web/src/server.rs` | carries the text out; no host file is written by a page |
| `ProjectGateway.exportOtio` | `apps/or_app/lib/project/{project_gateway,rust_project_gateway,remote_project_gateway}.dart` | one call; the remote gateway downloads, the Rust one returns the view |
| File menu + palette item | `apps/or_app/lib/shell/{platform_menus,app_shell}.dart` | a window writes `<project name>.otio` beside the project and names it in the notice; a page downloads it |
| Text download | `apps/or_app/lib/support/browser_download_{stub,web}.dart` | a blob and an anchor; nothing leaves the browser |

Measured:

| Check | Result |
|---|---|
| The route answers the host's document | `POST /api/otio/export` on the live Demo project → `clips: 2`, `complete: true`, `json` starting `{"OTIO_SCHEMA": "Timeline.1"` |
| A window writes the file | a UI scenario created a project, opened the palette, typed `otio`, pressed Enter: step 11 `wait_label "Exported"` passed and `OTIO desktop.otio` (353 bytes, valid Timeline.1) sat beside the scenario's project |
| A browser downloads it | command palette → `Export Timeline as OTIO…` in Chromium: download `Demo.otio`, 3 669 bytes, `OTIO_SCHEMA` present |
| The file is a real cut | `or project import-otio --file /tmp/or-otio-check.orproj --from /tmp/orweb/exported.otio` → `{"clips": 2, "tracks": 2, "skipped": 0, "unresolved": []}`, and `or media list` shows both media imported |

What remains for interchange: importing OTIO from the GUI (the CLI verb is the
supported path), EDL/XML, and the browser's lack of a chosen destination.

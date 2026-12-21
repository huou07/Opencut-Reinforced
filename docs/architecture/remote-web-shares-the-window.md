# The browser should run the same UI, not a second one

Last reviewed: 2026-12-20

Status: current (restored 2026-12-20). `crates/or_web` serves the staged Flutter web
build from `data/web` beside the executable, so the page is the window's own widget
tree; the intermediate handwritten native HTML/CSS/JavaScript presentation
(`crates/or_web/assets/`) is retired and no second editor is served. The shared
workspace/project handles described here are unchanged, and the Web-only host/client
Files screen, resumable upload/download, low-data mode, IndexedDB cache and PWA shell
live in the Flutter application and the embedded server. The desktop Flutter Linux
UI is unchanged. The dated sections below record how the Flutter Web client was
built and measured; see
[the remote web feature document](../features/remote-web-surface.md) and
[the 2026-12-20 restoration receipt](../evidence/2026-12-20/restored-flutter-web.md)
for the current surface and verification.

Implemented on Linux as of 2026-12-16. `crates/or_web` serves a staged
Flutter web build, so the page is the window's own widget tree, and the host now
owns project lifecycle, the Assistant, host speech (system espeak voices, host-managed
local engine controls and installed local engine voices), Whisper, caption and OTIO import,
media repair/relink, composition render routes and the live project handle shared by
both surfaces. Measured end to end in a browser, on the host's own core: project
creation/opening/switching/Save As and recents; playback, seeking and stepping; undo,
save and the timeline verbs; export + download (byte-identical to the host's file);
media import by upload (`POST /api/media/upload` → `<project dir>/imports/` → the
window's probe and `media.add`); OTIO export and import; captions; Clean up Audio and
Relink Source; host voiceover and Whisper captions; the Assistant and its MCP tools;
and the media artefacts a timeline's library draws. With no staged build, `/` answers
404; there is no fallback editor. The 2026-12-16 receipt
(`docs/evidence/2026-12-16/the-browser-owns-the-project.md`) records the browser
measurements, and the current capability list and gaps are in
[the Web feature document](../features/remote-web-surface.md). The dated frontier
sections below are historical measurements from 2026-12-10 and 2026-12-13, not the
current list.

## The request

> The web remote should use the whole interface and feature set of the main app —
> not its own UI, and not a second editor.

That is the right target, and at the time of this request the surface was neither:
it was a purpose-built page that re-drew a timeline, a viewer frame, a media list and
an inspector, and offered a handful of editing verbs. Every desktop feature it
lacked — import, export dialog, captions, effects, motion, transcripts, settings, the
assistant — was missing because the page never had it, not because the core could
not do it. The 2026-12-20 restoration replaced that page with the Flutter Web build
(its retired `crates/or_web/assets/` files are gone).

## What is already true, and makes this feasible

- **One core, one project.** `crates/or_web` serves the *open* project's own
  session; the page is a second view (`docs/adr/0027-…`). Nothing in this proposal
  changes that; it removes the second UI.
- **There is already a generic channel.** Beyond the hand-written routes the server
  exposes `/api/query` and `/api/command` (both routed to the application layer in
  `crates/or_web/src/server.rs`), plus `/api/events` (SSE), `/api/preview/frame`,
  `/api/media/{id}`, `/api/save` and `/api/checkpoint`. That is the same
  command/query protocol the desktop speaks.
- **The UI already talks through one seam.** Every screen calls
  `ProjectGateway` (`apps/or_app/lib/project/project_gateway.dart`, 141 methods).
  A `RemoteProjectGateway` that implements that interface over HTTP gives the whole
  existing UI a browser transport without touching a single widget.

## What blocked it before 2026-12-09 (measured that morning, since fixed)

1. **The Flutter app has no web platform at all.**
   `flutter build web` in `apps/or_app` answers:
   `This project is not configured for the web. To configure this project for the
   web, run flutter create . --platforms web`.
2. **The generated Rust bridge is native-only.** With a web platform added in a
   scratch worktree (`/tmp/wtweb`) and `flutter pub get --offline`, the build fails
   with ~900 errors, and they are not spread out:

   | count | error |
   |---|---|
   | 450 | `Error: The getter 'generalizedFrbRustBinding' isn't defined for the type 'RustLibApiImpl'` |
   | 225 | `Error: The getter 'handler' isn't defined for the type 'RustLibApiImpl'` |
   | 225 | `Error: The argument type 'RustLibApiImpl' can't be assigned to the parameter type 'BaseApiImpl<…>'` |
   | 36 | `Error: The argument type 'int' can't be assigned to the parameter type 'BigInt'` |
   | 3 | `Error: Type 'RustLibWire' not found` |

   plus 41 errors in four real files: `lib/project/rust_project_gateway.dart` (35),
   `lib/shell/session_restore.dart` (4),
   `lib/motion/motion_library_controller.dart` (1), `lib/main.dart` (1).
3. **Platform-bound code is concentrated.** 49 files under `apps/or_app/lib` import
   `dart:io`; 18 reference `dart:isolate`, `window_manager` or `path_provider`; none
   import `dart:ffi` directly, because all FFI sits behind `package:or_app_bridge`.

## What changed on 2026-12-09: the desktop UI compiles for the browser

`flutter build web` in `apps/or_app` went from `This project is not configured for
the web` to `✓ Built build/web`, and the error count went from ~900 to **0**. Four
things were in the way, and each one was a real defect rather than a missing feature:

1. **The generated bridge had no web half.** `flutter_rust_bridge.yaml` said
   `web: false`, so `frb_generated.dart`'s `if (dart.library.js_interop)
   'frb_generated.web.dart'` pointed at a file that did not exist — that is the 450
   `generalizedFrbRustBinding` and 3 `RustLibWire` errors. With `web: true` the
   generator emits `frb_generated.web.dart` (3 552 lines) and a `#[cfg(target_family
   = "wasm")] mod web` in `crates/or_app_bridge/src/frb_generated.rs`; the native
   build keeps the same `io` module it had, so nothing native changed.
   **The browser still never initialises it**: `main.dart` calls `RustLib.init()`
   only `if (!kIsWeb)`, because a page with its own core would be the second editor
   this document exists to prevent.
2. **`int` and `BigInt` are two spellings of Rust's `i64`.** A JavaScript number
   cannot hold 64 bits, so the web binding takes `BigInt` where the native one takes
   `int`, and a call site cannot be right on both by accident. `apps/or_app/lib/support/rust_i64.dart`
   names the difference once (conditional export; `rustI64(value)` returns `int`
   natively and `BigInt.from(value)` on the web), and the three call sites that build
   `rust.RememberedTab` use it. Values coming *back* only need `.toInt()`, which both
   types already have.
3. **`RustProjectGateway` cannot exist in a browser.** Its 33 remaining `BigInt`
   errors were the type system saying so. `apps/or_app/lib/project/project_gateway_factory.dart`
   is a conditional export: native gets `RustProjectGateway`, the web gets a factory
   that throws `UnsupportedError` naming this document, so a browser that is not
   wired yet says so once instead of silently doing nothing. `main.dart` asks the
   factory instead of naming the Rust class, and `projects/…/remote_project_gateway.dart`
   holds the real web implementation over an injectable transport, with
   `test/remote_project_gateway_test.dart` pinning the envelopes to the ones proven
   by hand below.
4. **Two members are referenced but absent on the web.** `ExternalLibrary.open` (the
   macOS bundled-framework loader) and `HookConfig.code` (the native-assets build
   hook) both exist only when there is native code. `kIsWeb` is not enough for the
   first — the compiler type-checks the body it never runs — so
   `apps/or_app/lib/support/macos_rust_library.dart` is a conditional export with a
   web file that returns `null`. The hook returns early when
   `!input.config.buildCodeAssets`, which is also what makes `flutter build web`
   stop failing at `Target build_hooks failed`.

What is still missing, in order: the transport wired to the host surface (a
`RemoteProjectTransport` over `fetch`/SSE), the local stores that use `dart:io`
(`PersistentRecentProjectStore`, `session_restore`, `path_provider`-backed
directories) which compile for the web but throw when used — the settings store is
the first one answered (`production/editor_settings_factory.dart`, `localStorage`),
and `flutter test --platform chrome` is the harness that found it; and then stage S2,
the `scripts/ui_scenarios/*.json` lanes against the web build, which is what will
decide whether "the same UI" is true feature by feature. `scripts/run_browser_lanes.sh`
and the `flutter-browser` gate lane are the start of that harness.

## The second road that bypasses the plan: 86 direct `rust.` calls

Measured 2026-12-10 with `grep -rn "\brust\." apps/or_app/lib --include=*.dart`, excluding
`apps/or_app/lib/project/rust_project_gateway.dart` itself: **86 call sites** import the
generated bindings and call them directly, in eleven files. On the desktop they are ordinary
calls; on the page they are a compile error at best and a hole at worst, because a surface
that reaches `rust.` never asks the gateway and so never learns there is a host on the far
side.

| file | calls | what the page loses |
|---|---|---|
| `apps/or_app/lib/screens/effect_browser_panel.dart` | 25 | the whole effect browser: entries, swatches, the search |
| `apps/or_app/lib/shell/app_shell.dart` | 17 | library search (`searchAssetLibrary`), licence summaries, the user-asset library |
| `apps/or_app/lib/updates/external_tools_panel.dart` | 11 | every tool row's probe |
| `apps/or_app/lib/screens/editor_inspector_panel.dart` | 8 | the inspector's direct reads |
| `apps/or_app/lib/rust_core_gateway.dart` | 8 | the core surface, until `WebCoreGateway` covers it |
| `apps/or_app/lib/screens/editor_timeline_dialogs.dart` | 5 | the timeline's dialogs |
| `apps/or_app/lib/shell/session_restore.dart` | 4 | restoring a session |
| `apps/or_app/lib/library/catalogue_bytes.dart` | 3 | catalogue bytes (the relink path) |
| others (`project_error_message.dart`, `export_capability.dart`, `asset_bytes_write.dart`) | 5 | the sentence and capability tables |

This is why `projectAssetCredits` cannot be routed yet even though it is the smallest method
left: it needs the catalogue (`or_core::asset_entry`), and the window reaches that through
`searchAssetLibrary` — a direct `rust.` call, not a gateway method. Routing the credits first
would mean inventing a second way to read the catalogue.

So the order the measurements now force is:

1. A gateway method for the catalogue (one read, `AssetEntry` list by query), replacing the
   25 + 17 call sites above in the two panels that need it.
2. Only then the methods that depend on it: `projectAssetCredits`, `importCatalogueAsset`,
   `relinkCatalogueAsset`, and the asset half of the media panel.
3. The rest of the 94 unrouted gateway methods, family by family, each with a lane that
   fails when the page and the window would read different facts.

## The frontier, represented on 2026-12-10

**Recount, 2026-12-13.** The interface holds 139 methods and 103 of them are routed; the
list below is the 2026-12-10 reading and stands as history. What the recount changed is
the SHAPE of the remainder: the mechanical group is gone. Of the 35 methods the page still
does not implement, every one needs a host surface (`or_web` route + bridge handler) rather
than an envelope the page already holds — twelve transcription verbs (model state, download,
job, proposal, cancel), seven composition verbs (ledger, render job, dependencies,
fingerprint, auto-refresh), three recovery verbs, and
the path-taking verbs a browser has no folder for (`importMedia` is the one exception: the
page imports through the server's upload door instead, `WebMediaImportGateway`). Since
2026-12-10 the mechanical group was routed and the media artefacts landed; see
[the picture receipt](../evidence/2026-12-13/the-page-draws-the-windows-pictures.md).

## The frontier, measured on 2026-12-10

76 of `ProjectGateway`'s 139 methods were routed and every one of them grew a lane that fails
when the page and the window would read different facts. The remaining 63 divide into three
groups, and only ONE of them is mechanical work:

**Mechanical, no new host surface** (a command or query that already exists and carries what
the page holds): `insertTimelineTextClip`, `updateTimelineTextClip`,
`insertSequenceTextClip`, `updateSequenceTextClip`, `insertSequenceCaptionClip`,
`insertTimelineClip`, `insertTimelineCompoundClip`, `setTimelineClipVisualSettings`,
`setTimelineClipAnimation`/`getTimelineClipAnimation`, `addTimelineBus`,
`setTimelineBusState`, `updateTimelineBusRoom`. Several of these are NOT small: a text insert
needs `ClipSettings::Visual(VisualSettings::default())` written out, and a bus write takes the
whole list while `timeline.sequence.settings` describes a bus with `id` and `name` only.

**Blocked on a host surface the page has no route to** — the work is in `or_web`/
`or_app_bridge`, not in the page: `requestMediaThumbnail`, `requestMediaWaveform`,
`readMediaArtifact` (`MediaArtifactService` lives on `ProjectHostHandle`, which the server's
`Context` does not hold), `startExport` (needs the destination + download decision),
`cleanUpAudio` (measures a noise floor from the source file with FFmpeg),
`trackTimelineClip` (a frame-by-frame measurement on the host's CPU), the transcription family
(nine methods around a model download and a job), the motion/composition family (eight), and
`inspectRecovery`/`applyRecovery`/`discardRecovery` (`Context` carries no project path).

**Blocked on a read the core does not answer yet**: `sequenceTimeline`. `timeline.tracks` v2
answers `{locked, muted, solo, visible}` while `ProjectTimelineTrackState` wants
`gainMillidecibels`, `panBasisPoints` and `effects`; the clips answer omits `mediaName`,
`hasAudio`, `animated` and `link`. A page that assembled it from what exists would draw a
timeline that silently loses every track fader and every clip name, which is worse than the
"could not be read" the panel shows now.

Two refinements measured later the same day, which change that order:

- `sequenceTimeline` needs NO core query: `project.sequence.timeline` (schema 1) already
  answers `tracks[].state` as the FULL `TrackState` (gain, pan, bus, send, effects, bypassed)
  and `markers`. What is missing is a page-side decode: `TimelineClipState`'s content is
  `media`/`text`/`caption`/`compound` with defaults omitted (so absence IS the default),
  `mediaName`/`hasAudio` need a join the bridge does host-side from the media page and which
  the page can do with its own `mediaDisplayName`, and `formatting` needs a text-formatting
  decoder the page has never had.
- the whole clip-UPDATE family (text, caption, visual settings, animation) is waiting on ONE
  thing: `timeline.clip.update` restates the entire `content` and `ClipSettings`, so the page
  must keep each clip's raw maps beside its decoded fields — the pattern `_wholeTrackState`
  already uses for tracks — instead of writing the engine's default settings document into
  Dart.

So the first step is not a core query but a page-side change: keep the raw clip document.

The order the measurements point to next: one core query for a track's whole state (unblocks
the sequence panel and the sequence inspector), then a host route for the three media artefact
reads, then the export start with its download.

## What a browser person hits next, measured 2026-12-13

106 of the 141 `ProjectGateway` methods are routed (recounted 2026-12-13, after playback,
export start, the browser upload, OTIO import and the host session's close landed). The
other 35 nearly all have a call site in the app, so the order below is close to the order
a person meets them. Counts are call
sites outside the gateway files, from a scan of `apps/or_app/lib`. `importMedia` itself is
still absent from the gateway because the page does not take host paths: its import is
`importUploadedMedia` (bytes → `<project dir>/imports/` → the same `media.add`), so this
row now affects only the desktop-only callers — music generation, narration and audio
cleanup:

| verb | sites | what it needs |
|---|---|---|
| `importMedia` | 5 | FFmpeg probe on the host's disk (duration, streams) plus a picker decision |
| `transcription*` (12 verbs) | 15 | a model download, a job, and the host's CPU |
| `importReviewedTimelineCaptions` | 3 | host files |
| `insertTimelineCompoundClip` / `insertTimelineTextClip` | 4 | a default `VisualSettings` document |
| `getTimelineClipVisualSettings` / `updateTimelineClipVisualSettings` | 3 | a `ProjectClipVisualSettings` model (~40 fields) |
| `recovery` trio | 3 | `Context` carries no project path |
| `composition*` (6) | 6 | the motion renderer on the host |
| the rest (1 each) | 11 | export, media artefacts, bus list, FFmpeg measurement |

That ordering changes the frontier's own advice: the two items this document used to put first —
a core query for a track's state and a core query for the sequence panel — are both DONE
(``project.sequence.timeline` for the panel, `_clipEntry` + `timeline.track.set_state` for a track`), and `close` is now routed too (`POST /api/close` → `SharedProjectHost::close_shared`,
with a 409 when the host refuses unsaved work), and media artefacts are served from the
window's own cache (`POST /api/media/artifact` asks and waits, `GET /api/media/artifact`
returns the bytes under the key the host chose), so a library row draws the same picture
the window draws. What is left at the top is the transcription model download and job, then
composition rendering and the recovery verbs.

## The wrong road, named so it is not taken

`flutter_rust_bridge_codegen` can generate web/wasm bindings, and doing that would
make the build compile. It would also give the browser **its own Rust core and its
own copy of the project** — a second editor, with two revisions of one file and no
single authority. The request explicitly excludes that, and so does this plan.

The web build must not import `rust_project_gateway.dart` or `or_app_bridge` at all;
on web the gateway is the remote one, and the host is the only writer.

## Staged plan

**S1 (first slice shipped 2026-12-13) — the app compiles for web against a remote gateway.**
Conditional imports so `main.dart` starts either `RustProjectGateway` (native, FFI)
or `RemoteProjectGateway` (web, HTTP); implement that gateway over
`/api/query`, `/api/command`, `/api/save`, `/api/checkpoint`, `/api/events`,
`/api/preview/frame`, `/api/media/{id}`; replace the 49 `dart:io` uses with
conditional imports or `kIsWeb` guards. `crates/or_web` then serves the built
bundle at `/` in place of the bespoke page.

**S2 — parity, measured.** Run the existing `scripts/ui_scenarios/*.json` against the
web build, so "the same features" is a lane count and not a claim. Today's native
surface is measured by 176 scenario files and the widget suite; the page is measured
by nothing comparable, which is the honest reason it drifted.

**S3 — remove the second UI.** Delete `assets/app.js`, `assets/app.css`,
`assets/index.html` and the routes that existed only for them, *after* S2 covers the
journeys, so nothing is dropped silently. Completed 2026-12-20: the handwritten
client is gone from `crates/or_web/assets` and the Flutter Web build is the only
presentation served; the useful backend routes (uploads, host browsing, downloads)
remain.

## The read path: what it costs, measured, and the one decision it forces

The browser gateway has to turn the host's JSON into the same models the window
draws. That is not a small mechanical step, and it is worth stating the size before
choosing how to do it:

- The UI calls **129 of the 147** `ProjectGateway` methods somewhere, and
  `apps/or_app/lib/shell/app_shell.dart` alone calls **103** of them.
- Drawing one timeline needs five queries (`project.summary`,
  `timeline.tracks.list`, `timeline.clips.list`, `timeline.sequence.settings`,
  `preview.state`) and their models already carry ~100 fields between them:

  | model | fields |
  |---|---|
  | `ProjectTimelineTracks` | 5 |
  | `ProjectTimelineTrack` | 4 |
  | `ProjectTimelineTrackState` | 14 |
  | `ProjectTimelineClipPage` | 9 |
  | `ProjectTimelineClip` | 17 |
  | `ProjectTimelineSequenceSettings` | 5 |
  | `ProjectPreviewState` | 19 |
  | `ProjectMediaPage` | 8 |
  | `ProjectMediaItem` | 19 |

  plus their nested types (`ProjectRationalTime`, the clip's visual and audio
  settings, the media video/audio details). Across the whole bridge there are
  **76 view classes** the UI names.
- The classes the code generator produces (`packages/or_app_bridge/lib/src/rust/api/*.dart`)
  have constructors and `hashCode` but **no `fromJson`**: there is nothing to decode
  into without writing the decoder.

Three ways to close that gap, with what each costs:

1. **Hand-written decoders.** ~500–800 lines for the editor's own read path and far
   more for the rest, and each field copies a serde name by hand. Every mismatch is
   silent until a screen draws the wrong number.
2. **`#[frb(json_serializable)]` so the generator emits `fromJson`/`toJson` from the
   same struct that produced the JSON.** Tried on 2026-12-09: the codegen accepts the
   attribute and emits `factory ProjectCompositionDependencyView.fromJson(Map<String,
   dynamic> json)`, then stops with `Error: MissingDep: Please add freezed to your
   dev_dependencies. (version >=1.0.0)`. So this road costs three dev dependencies
   (`freezed`, `freezed_annotation`, `build_runner`) and a `dart run build_runner`
   step in `scripts/regenerate_bindings.sh`, on all three hosts, for generated glue
   that cannot drift from serde.
3. **A second, hand-shaped protocol** with its own small models per screen. Rejected:
   it is the "second answer to one question" this document keeps refusing.

Recommendation, for the owner to accept or refuse: take road 2 when the read path
starts, because the number above is what it is — a hundred fields for one screen — and
because the alternative makes field names a thing people type by hand. Road 1 stays
open for the handful of models a single screen needs if a decision is not wanted yet.

## Decisions S1 cannot make by itself

Three features cannot become browser-native, and each needs an answer that keeps the
host as the only writer:

- **Import.** A browser file picker yields bytes in the sandbox, not a path on the
  host. Either upload the bytes (`/api/upload` + the existing media import command) or
  offer "import on the host" and let the person pick in the desktop window.
- **Export.** Every export destination is a host path. The browser can ask the host to
  export to a remembered folder and then download the result, or the dialog can say
  the destination is chosen on the host.
- **Capture.** The motion rasteriser runs on the host; the browser can only ask for it
  and wait. Voice recording runs in the browser microphone but the host is still the
  only writer: the browser stages the take bytes with `/api/media/upload?stage=1`, and
  the ordinary host import and placement path adds it to the timeline (see
  [the recording receipt](../evidence/2026-12-16/the-page-records-a-take.md)).

## What was proven today, not assumed

The plan depends on one claim — that the browser can speak the *same* protocol the
desktop speaks — so it was driven by hand against the surface the installed release
was serving (`0.1.32+48bec4d2`, project `Demo`):

```
POST /api/query   {"kind":"query","request":{"query_id":"project.summary",
                   "schema_version":1,"project_id":"fa7f6d7a-…",
                   "project_instance_id":"2c8b9d68-…","arguments":{}}}
→ {"kind":"query","result":{"query_id":"project.summary","schema_version":1,…,
   "project_revision":6,"name":"Demo"}}

POST /api/command {"kind":"command","request":{"command_id":"timeline.track.add",
                   "schema_version":2,…,"expected_project_revision":6,
                   "arguments":{"track_id":"…","kind":"audio"}}}
→ {"kind":"command","result":{"command_id":"timeline.track.add",…,
   "before_revision":6,"after_revision":7,"changed":true,"change_set":…}}

GET  /api/session → {"project_revision": 7}
```

So a plain HTTP client — which is what a Flutter web build is — issues the app's own
envelopes, gets the app's own result envelopes back, and the desktop window's session
sees the change. `ApplicationRequest` is `#[serde(tag = "kind", content =
"request")]` (`crates/or_core/src/application/types.rs:3242`), so one adapter in
`RemoteProjectGateway` covers every command and query: the envelopes differ in their
`command_id`/`query_id` and `arguments`, not in their transport.

## What S1 looks like as built (2026-12-13)

`crates/or_web` serves the Flutter web build from `data/web` beside the executable
when one is staged (`OR_WEB_BUNDLE` overrides the path). There is no fallback page:
an install without a staged build answers 404 at the root rather than serving a
second UI. The 2026-12-20 restoration removed the intermediate native presentation,
kept the backend upload/browse/download routes, and added compression for
HTML/CSS/JS/JSON/SVG/wasm, ETag/`If-None-Match`, immutable `?v=` caching, a bounded
Flutter shell service worker (`apps/or_app/web/sw.js`), manifest/icons and the
Web-only Flutter Files screen and resumable transfer clients.

The page is the window's own Flutter app, so the gateway is `RemoteProjectGateway`
over `POST /api/query`, `POST /api/command`, `POST /api/save`, `POST /api/checkpoint`,
`GET /api/events` and the preview routes. `/api/session` now carries the project's
`path`, which is how a browser tab attaches to the project the host already has
open instead of opening a second copy of the file.

One route pair changed shape because a browser has no render texture. A window
receives frames as a texture; a page reads `GET /api/preview/state` (a pure read for
the transport bar), posts `POST /api/preview/tick` while playing so the shared
runtime renders on its own request without blocking the state read, and asks
`GET /api/preview/frame` for a PNG. The frame route stops seeking while the transport
runs — before that, every still request sought the runtime, and a seek stops it, so
play went `playing: true` and froze. The page keeps at most one still request in
flight (latest frame wins), asks for the viewer's display width (clamped 320–1280,
640 in low-data mode) instead of full canvas width, skips IndexedDB frame caching
during playback, ignores repeated state objects so the timeline/viewer do not rebuild
at 60 fps, and isolates the playhead as a small repainted/transformed overlay rather
than rebuilding tracks and clips. Measured on Showcase A at 20 s on 2026-12-20:
~25–28 fps with ~17 ms host ticks, ~80 KB PNG frames and a 60 fps UI (heavy neural
matting segments remain host-inference bound). The original measurements are in
[evidence](../evidence/2026-12-13/the-browser-serves-the-window.md).

Export runs on the host through the application contract's `Export` request, and a
page asks `/api/export/download` for a destination it started. The route answers only
a destination in this surface's own bounded list: the port has no auth by design, so
a route that served any path a page named would hand the disk to the VPN. A browser
names its destination from the project's folder (it has no folder picker), and the
receipt's action is Download rather than reveal.

`scripts/stage_web_bundle.sh` is the packaging step: `flutter build linux` rewrites
the bundle directory, so a staged build must be copied in after it and before
`scripts/package_linux_deb.sh`. A release build uses `flutter build web --release
--no-web-resources-cdn`; the local debugging build uses `-O0 --source-maps` and is
not shippable.

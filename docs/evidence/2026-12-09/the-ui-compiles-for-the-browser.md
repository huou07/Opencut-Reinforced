# The desktop UI compiles for the browser

**Date:** 2026-12-09
**Host:** Debian 13 (Linux), Flutter 3.47.5, `flutter_rust_bridge` 2.13.0
**Scope:** the compile step only — nothing in a browser has run yet; no macOS or
Windows lane in this receipt (the three-host gate covers the tree, not the browser)
**Plan this serves:** [remote-web-shares-the-window.md](../../architecture/remote-web-shares-the-window.md)

## What was true this morning

`flutter build web` in `apps/or_app` answered `This project is not configured for
the web`; with a platform created in a scratch worktree it failed with ~900 errors,
dominated by the native-only generated bridge (450 `generalizedFrbRustBinding`, 225
`handler`, 225 `BaseApiImpl`, 36 `int`/`BigInt`, 3 `RustLibWire`).

## What changed

| Piece | Path | Why |
|---|---|---|
| `web: true` + the web half of the binding | `packages/or_app_bridge/flutter_rust_bridge.yaml`, `packages/or_app_bridge/lib/src/rust/frb_generated.web.dart`, `crates/or_app_bridge/src/frb_generated.rs` | the native half was the only half |
| Rust's `i64` named once | `apps/or_app/lib/support/rust_i64.dart` (+ `_native`, `_web`) | `int` natively, `BigInt` on the web |
| The gateway chosen by the compiler | `apps/or_app/lib/project/project_gateway_factory.dart` (+ `_native`, `_web`), `apps/or_app/lib/project/remote_project_gateway.dart` | a browser has no core of its own |
| The macOS framework loader kept out of the web build | `apps/or_app/lib/support/macos_rust_library.dart` (+ `_native`, `_web`) | `ExternalLibrary.open` does not exist there, and `kIsWeb` is not enough because the body is still type-checked |
| The native-assets hook no-ops without code assets | `packages/or_app_bridge/hook/build.dart` | `HookConfig.code` throws when `buildCodeAssets` is false |
| The web platform itself | `apps/or_app/web/`, `apps/or_app/.metadata`, `apps/or_app/analysis_options.yaml` | `flutter build web` needs it |

## Verification

| Lane | Command | Result |
|---|---|---|
| Web build | `flutter build web --no-tree-shake-icons --no-wasm-dry-run` (worktree copy of this tree) | `✓ Built build/web`, exit 0 — **0 errors**, from ~900 |
| Error count by stage | same command, four runs | 900 → 34 → 5 → 2 → 0 |
| Dart analysis | `flutter analyze` | `No issues found!` |
| Widget and unit lanes | `flutter test` | 1362 passed, 6 skipped (`+1362 ~6`), including 4 new lanes in `test/remote_project_gateway_test.dart` |
| Rust build | `cargo check -p or_app_bridge --locked` | finished in 9.10 s (the wasm module is `#[cfg(target_family = "wasm")]` and is not compiled natively) |
| Repository checks | `bash scripts/check-repo.sh` | `Repository hygiene checks passed (1932 tracked files…)` |
| Binding generator | `bash scripts/regenerate_bindings.sh --check` | `Generated bindings carry their clippy exemption.` |

## The new lanes, and what they pin

`apps/or_app/test/remote_project_gateway_test.dart` (4 lanes) asserts the exact JSON
a browser will send, against the shapes a hand-issued request produced against the
running surface earlier the same day (`{"kind":"query","request":{"query_id":…}}` →
`{"kind":"query","result":{"project_revision":6}}`; `{"kind":"command","request":{…,
"expected_project_revision":6}}` → `{…,"before_revision":6,"after_revision":7}`). It
also pins that a refusal keeps the host's own `code` and `message`, that a command
uses the revision the last answer reported (not the one it attached with), and that
a method with no route throws an `UnsupportedError` naming the document that
explains what is left.

## The first thing a browser said, and what it cost to answer

A compile is not a test, so the same day the build started passing, the existing
lanes were run *in* a browser: `flutter test --platform chrome` with Chromium on
Debian. `test/editor_settings_test.dart` answered
`00:00 +2 -3: Some tests failed.` — three of five lanes dead with
`Unsupported operation: _Namespace`, which is `path_provider` asking for a support
directory a browser does not have.

The three failures are file-system lanes by construction (`Directory.systemTemp` in
the test body), so the answer had two halves:

- **The seam.** `apps/or_app/lib/production/editor_settings_factory.dart` is a
  conditional export: native returns the file-backed store, the browser returns the
  same store with a loader and a saver over `localStorage`
  (`editor_settings_factory_web.dart`, key `or.editor-settings.json`). The store
  itself is untouched — its `loader`/`saver` hooks already existed for tests.
  `package:web` becomes a direct dependency at the version the lockfile already
  carried transitively (1.1.1), and the four `EditorSettingsStore()` call sites ask
  the factory instead.
- **The lanes.** `apps/or_app/test/editor_settings_web_test.dart` carries
  `@TestOn('browser')` and covers what the file lanes cannot: the surface is on by
  default and turning it off survives a second store, a stored value from before the
  keys existed reads as on, and a value that cannot be parsed is a default rather
  than a refusal. Three lanes, green in Chromium on Debian.

They are run by `scripts/run_browser_lanes.sh`, which collects every file declaring
`@TestOn('browser')` so a future browser lane joins without a second list, and by a
new `flutter-browser` lane in `scripts/local_gate.sh` — because the gate is where a
host with no browser must say so instead of passing.

## The transport, and how it is tested without a server

`project/web_surface_transport.dart` is the browser's end of the host surface:
`fetch` to the page's own origin, `content-type: application/json`, JSON body,
JSON answer, and a refusal raised with the host's own `code`/`message`.
`attachToHostSurface(transport)` reads `/api/session` — the flattened
`project.summary` result (`ProjectSummary`,
`crates/or_core/src/application/types.rs:2722`, carries `project_id`,
`project_instance_id`, `project_revision`) — and returns a gateway pointed at the
project the host has open, so the browser's first command is never written against a
revision it guessed.

Two kinds of lane cover it:

- `test/remote_project_gateway_test.dart` (6 VM lanes) pins the envelopes, the
  revision the second command uses, a refusal's code and sentence, and that an
  unreadable `/api/session` refuses with `WEB_SESSION_UNREADABLE` instead of
  attaching to nothing.
- `test/web_surface_transport_web_test.dart` (`@TestOn('browser')`, 2 lanes) drives
  the real `fetch` through a `data:` URL — a URL a browser can fetch with no server
  behind it — so request, response, `text()` and `jsonDecode` all run as they will
  against the window, and only the address differs. A body that is not a JSON object
  is refused by name (`WEB_BAD_ANSWER`).

## Attaching, and the first screen's worth of the gateway

`RemoteProjectGateway` now attaches lazily: `openProject(path)` reads `/api/session`
and returns a `RemoteProjectSession` that carries the gateway rather than a second
copy of the identifiers — one place knows which revision the next command is written
against. `summary()` answers from the same handshake, so the window's project name,
`dirty` flag and revision (as a `BigInt`, which is the type `ProjectReadModel`
already uses) reach the page without a second round trip. `descriptorPath` is empty
on purpose: it is the host's path for the file, every surface that prints it already
asks whether it is empty (`apps/or_app/lib/screens/settings_screen.dart:664`), and a
browser cannot open a path of its own.

Three lanes hold that down: opening attaches and the summary carries the host's
name, dirty flag and revision; ten concurrent calls attach once (a handshake per call
would be ten round trips for one answer); and a failed attach is retried rather than
remembered, because the host may simply still be starting.

## The host's own facts, so the page cannot disagree with the window

The page needs `appInfo`, `health` and `capabilities` before it can draw anything,
and those describe the *host* — the process that served the page. Serving them from
the bundle would let a browser say `0.1.30` beside a window running `0.1.32`, so
`crates/or_web/src/server.rs` gained `GET /api/app-info` and
`GET /api/capabilities` beside the `/api/health` it already had, each reading
`or_core::app_info()` / `or_core::capabilities()` — the same calls the bridge's own
`app_info()`/`capabilities()` make
(`crates/or_app_bridge/src/api/mod.rs:20`). `crates/or_web/tests/server.rs` asserts
the route answers the version and name `or_core` reports and every capability id with
its version, so the two cannot drift.

`apps/or_app/lib/core_gateway_web.dart` reads those three routes into the same
`AppInfo`/`HealthStatus`/`Capability` types the native gateway returns, and
`core_gateway_factory.dart` picks it for the browser. The three machine-level members
(`performanceReport`, `encodingPlan`, `setGraphicsPreference`) still throw an
`UnsupportedError` that names the plan: they describe *this* machine's CPU, GPU and
encoders, and the surface does not publish them. A page that guessed would be showing
numbers about a machine it is not running on.

Four VM lanes hold it: the version shown is the host's, capabilities keep the host's
order, a host that answers in another shape is refused (`WEB_FIELD_MISSING`), and the
machine-level members say what is missing.

## The Windows host, and the two defects the browser lane found there

The lane failed on Windows at 300 s. Both causes were real and are recorded here
because the first one has nothing to do with browsers:

1. **A cold native-assets build could not find clang's own headers.**
   `flutter test --platform chrome` still builds the bridge's native assets, and on a
   cold cache the build stopped at
   `libavutil/adler32.h:30:10: fatal error: 'stddef.h' file not found` /
   `Unable to generate bindings: ClangDiagnostic(...)`. `stddef.h` is clang's builtin
   header, not FFmpeg's: it exists at
   `C:\msys64\clang64\lib\clang\23\include\stddef.h`, exactly where clang expects
   it relative to `C:\msys64\clang64\bin\libclang.dll`, and bindgen still could not
   find it. `packages/or_app_bridge/hook/build.dart` now discovers that directory
   from `LIBCLANG_PATH` and passes it as `BINDGEN_EXTRA_CLANG_ARGS=-I<dir>`, keeping
   any value that was already there. Measured after the change, with
   `.dart_tool/hooks_runner` deleted: the Rust build completed and the test suite
   began loading, instead of failing in bindgen.
2. **Then the browser closed the connection.**
   `Failed to load "test\editor_settings_web_test.dart": Connection closed before
   test suite loaded.` The suite compiles and Chrome starts, but the tool's connection
   to it dies as the suite loads — in about two seconds, so this is not a timeout.
   Stating `CHROME_EXECUTABLE` explicitly changed nothing, which rules out browser
   discovery: the failure is at suite load, not at launch. Not diagnosed further in
   this session; the next question is what the page reports in its console before the
   connection closes. Until then `OR_BROWSER_LANES=0` on that host records the lane in
   `skipped` — a gate that says which lane it did not run is honest, and a permanently
   red host is not usable. The gate at `1e7b2fbe` therefore reports Windows as
   `partial` with `"skipped": ["flutter-browser"]` and every other lane green.

## The third store, and the one that has no browser answer

`PersistentSessionStore` keeps the window's tab list in a file, read and written
through the Rust session model (`or_core::workspace_session`) — the format and the
validation live there, so this is a path and a mapping, not a second description of
what a session is. A browser has neither the file nor the bridge, and more
importantly it should not have the list: the page did not open those projects, and
offering to restore a tab that belongs to a window on another machine would be the
second editor this work exists to avoid.

So `shell/session_store_factory.dart` is a conditional export whose browser half
returns `MemorySessionStore` — an empty session, and a save that keeps nothing. The
decisions are each visible in one place instead of being implied by an exception, and
two browser lanes hold them: a browser starts with no remembered tabs, and saving one
keeps nothing.

With that, the three stores the window boots with — editor settings, recent projects,
session — each have a named browser answer.

## Saving from the page, without a second copy of the project

`save()` and `autosaveCheckpoint()` are routed to `/api/save` and `/api/checkpoint`,
which run `host.save()` and `host.autosave_checkpoint()` on the one open project — so a
page cannot write a second copy beside the file the window is editing. Both report the
revision (and the dirty flag) the host produced, and the summary the caller gets back
comes from the handshake rather than a second round trip: one save is one request.

Three lanes hold it: a save moves the revision the next command will use and returns a
model whose `dirty` is false (a save is what clears the flag — the handshake's copy
would otherwise report unsaved work that was just saved), a refused save keeps the
host's `code` and `message`, and a checkpoint reports what it wrote.

## The first model of the read path, and what one model costs

`listTimelineTracks` is routed: `timeline.tracks` with `schema_version: 2` (the host
answers v1 for schema 1 and the two disagree about what a track carries), decoded into
`ProjectTimelineTracks`/`ProjectTimelineTrack`/`ProjectTimelineTrackState`.

The fixture is real, not invented: `apps/or_app/test/fixtures/timeline-tracks-v2.json`
is what `or timeline tracks --project … --json` printed for a project with one video
track on 2026-12-09, and `test/remote_timeline_tracks_test.dart` decodes that body into
the window's model (3 lanes: the shape becomes the model, the query asks for the
version the decoder reads, and a track kind this page does not know is refused with
`WEB_TRACK_KIND_UNKNOWN` rather than drawn in the wrong lane).

The loop is closed on the Rust side too: `crates/or_web/tests/server.rs` adds a track
through the page's own command and asserts `timeline.tracks` answers
`timeline_tracks_v2` with the keys the Dart decoder reads (`track_id`, `kind`,
`clip_count`, `state.locked/visible/muted/solo`). A rename on either side fails a lane
instead of drawing an empty timeline.

**Measured cost for one model: 108 added lines** in
`apps/or_app/lib/project/remote_project_gateway.dart` for the query, the decoder, the
kind switch and four small readers, plus 26 lines of lane and a 20-line Rust contract
test. The timeline's remaining four queries carry bigger models
(`ProjectTimelineClip` 17 fields, `ProjectPreviewState` 19), so road 1 for one screen
is roughly 400–500 lines of decoder with a fixture lane each — which is the number the
decision in the architecture document needs.

## The second model: a clip page, and what "only what draws" means

`listTimelineClips` asks `timeline.clips` with `schema_version: 2` and decodes
`timeline_clip_page_v2` into `ProjectTimelineClipPage`. Only what a timeline strip
needs is read — the clip's place, its length, its kind, its media — because the visual
and audio settings are their own gateway calls and are not carried by this page at all.
A clip that draws is therefore not a claim that its inspector is routed.

**Measured cost: 99 added lines**, against 108 for the track list. Two models, two
fixtures:

| fixture | captured from |
|---|---|
| `apps/or_app/test/fixtures/timeline-tracks-v2.json` | `or timeline tracks --project … --json` (one video track) |
| `apps/or_app/test/fixtures/timeline-clips-v2.json` | `or timeline clips --project … --track … --json` (one half-second media clip) |

`test/remote_timeline_clips_test.dart` decodes the second (3 lanes: the page becomes
the model, the query carries the track and the paging, and a clip kind this page does
not know is refused with `WEB_CLIP_KIND_UNKNOWN` rather than drawn as media).
`crates/or_web/tests/server.rs` asserts the route answers `timeline_clip_page_v2` with
`track_id`, `items`, `total_count`, `offset`, `limit`.

Two models in: **207 lines of decoder, 4 fixtures-worth of shape knowledge, 6 Dart lanes
and 2 Rust contract lanes.** The remaining three queries of this screen
(`timeline.sequence.settings`, `preview.state`, `media.list`) and then the mutating
calls are the same shape of work, which puts one working browser timeline at roughly
six to eight hundred lines — the number to weigh against freezed + build_runner.

## The third model: the sequence's own settings

`timelineSequenceSettings` asks `timeline.sequence.settings` and decodes
`timeline_sequence_settings` into `ProjectTimelineSequenceSettings`. The fixture,
`apps/or_app/test/fixtures/timeline-sequence-settings.json`, is what
`or timeline settings --json` printed for a project with a 24/1 rate, a 1920×1080
canvas and a master ceiling of −100 millidecibels.

The distinction the second lane holds: **a sequence with no rate and no canvas reads
as absent, not as zero.** `sequence_frame_rate: null` is a project that has not said
what rate it plays at; `0/0` would be a rate, and a timeline drawn at it would divide
by zero somewhere downstream. `master.gain_millidecibels` is absent from the host's
answer and therefore 0 (unity), while `ceiling_millidecibels` stays null unless stated.

**Measured cost: 50 added lines** — the shape is five fields, and most of the length is
the three nested objects.

Three models in: **257 lines of decoder**, 3 fixtures captured from the host, 8 Dart
lanes and 3 Rust contract lanes.

## The fourth model: the media library, and the line between absent and invented

`listMediaPage` asks `media.list` (offset, limit, an optional search that is *absent*
rather than empty when there is none) and decodes `media_page` into `ProjectMediaPage`.
The fixture, `apps/or_app/test/fixtures/media-page.json`, is what
`or media list --json` printed for one 0.5-second clip's source.

This is where the answer and the window's model disagree on purpose, and the lane says
so out loud: the host answers an id, the source it points at, and the probe's metadata.
The window's `ProjectMediaItem` also carries preformatted video and audio summaries,
provenance, and the catalogue credit — **none of which is in this answer**, because the
bridge builds them from sources this query does not include. Those stay `null`, and
`test/remote_media_page_test.dart` asserts they are null (3 lanes: the shape becomes the
model, what the answer does not carry stays absent rather than invented, and a search is
passed through while no search is absent). What the library actually draws — the name
from the source, the format list, the duration as `64/125` — is all present.

A browser that formatted "1080p · h264" from the streams itself would be a second
description of the same file; the honest consequence is that the page's inspector will
show less than the window's until a route carries the bridge's view.

**Measured cost: 92 added lines.** Four models in: **349 lines of decoder**, 4 fixtures
captured from the host, 11 Dart lanes and 4 Rust contract lanes.

## The fifth model, and the first route that had to be added for it

`/api/preview/state` did not exist: the surface could render a frame and say nothing
about where the playhead was. The route needed a way for the server to ask the runtime,
and `or_web` deliberately owns no runtime, so `PreviewFrameHandler` gained a **defaulted**
method `fn state(&self) -> Option<PreviewStateSnapshot>` and a new
`PreviewStateSnapshot { position_numerator, position_denominator, playing, width,
height, generation, frame_sequence, carries_sound }`. Defaulted, not required: a test
harness that only answers frames should not have to implement a transport, and the route
says "not ready" for it instead.

`crates/or_app_bridge/src/api/web_surface.rs` implements it on `HostFrameRelay`, which
already held the runtime and the session, so the page and the window describe one session
at one revision.

Two answers the page must tell apart, and both are lanes: `WEB_PREVIEW_ABSENT` (no
runtime at all) and `WEB_PREVIEW_NOT_READY` (a runtime that has published nothing). A
browser showing a playhead at zero for either would be inventing a position.

**The fixture cannot drift:** `apps/or_app/test/fixtures/preview-state.json` is compared
*for equality* against the route's own body by
`crates/or_web/tests/server.rs::the_preview_state_route_answers_the_shape_the_page_reads`,
and the Dart lane decodes the same file. One file, both languages.

The route carries eight numbers; `ProjectPreviewState` carries nineteen. The meters, the
scopes, the content end and the sequence rate stay absent in the page, and the lane
asserts they are absent — a meter drawn at silence because nobody measured it would be
lying slowly.

**Measured cost: 61 lines of route + 84 lines of lane on the Rust side, 42 lines of
decoder.** Five models in: **391 lines of decoder**, 5 fixtures, 14 Dart lanes and 6 Rust
contract lanes.

## Hearing the host: the event stream, and what can be tested without a browser

`/api/events` already existed — the surface writes server-sent events
(`crates/or_web/src/server.rs:755`), one frame per announcement:
`event: <kind>` and `data: {"sequence":N,"kind":"project_changed"|"project_saved"|
"session_closing","project_revision":M,"dirty":bool}`, opened by a `: connected`
comment so a reconnect is not mistaken for a silent failure. The transport gained
`Stream<Map<String, Object?>> events()`; `WebSurfaceTransport` implements it with
`EventSource`, listening for the three named kinds and closing the source when the host
says the session is ending.

The honest split: `EventSource` is a browser object and cannot be driven by
`flutter test --platform chrome` without a server behind it, so the **reading** is a
plain function — `RemoteHostEvent.tryParse` — and that is what the lanes hold (4 lanes:
a change names its revision, a save clears the dirty flag, the closing announcement ends
the stream, and a frame this build does not understand is skipped rather than fatal).
An unknown `kind` is carried rather than dropped: a newer host saying something new is
not a reason to stop listening.

The interfaces' five fakes in the test tree each gained one line
(`events() => const Stream.empty()`), which is the cost of putting the stream on the
transport instead of inventing a second interface for it.

## Compiling the browser target is a lane, because analyze is not the same reader

`controller.onCancel = source.close;` passed `flutter analyze` and failed the web
compiler with `Tear-offs of external extension type interop member 'close' are
disallowed`. The only lane that saw it was `flutter-browser`, after two hosts had
already gone red. So the gate now has a **`flutter-web-build`** lane:
`flutter build web --no-pub --no-tree-shake-icons --no-wasm-dry-run`, measured at 18 s
cold and under 1 s incremental on Debian 13.

Red proof, run before committing the lane: with the tear-off put back, the lane fails
with `Error: Failed to compile application for the Web.`; restored, it prints
`✓ Built build/web`.

## The web gateway is a gateway now, not a thrown exception

`project_gateway_factory_web.dart` returned an `UnsupportedError` whose message pointed
at the plan. It now returns `RemoteProjectGateway(transport: WebSurfaceTransport())`:
attaching is lazy, so the factory stays synchronous, and a host that is still starting is
a sentence on the first call rather than a page that could not be constructed at all.

What the page can do today: read tracks, clips, sequence settings, the media page and the
preview state; save and checkpoint; hear changes. Everything else throws an
`UnsupportedError` that names the plan, so the first screen that needs one says which —
which is the list the next increment should be built from rather than guessed.

## The projects screen, in a browser: one row, and an honest reason

The page has no list of files to offer. It cannot open a path on the host's disk, so a
remembered path would be an offer it cannot keep — which makes the `localStorage` index
written earlier the wrong shape for this screen. `recent_projects_factory_web.dart` now
returns `HostWindowProjectStore`: `load()` answers exactly one row,
`HostWindowProjectStore.rowName` = "The project this window has open", with an **empty
path** because attaching is not a file open, and `record`/`updateName` return that same
row — a page cannot add a project it cannot open.

The `PersistentRecentProjectStore` class stays: it is what the native target uses. What
changed is which store the browser picks, and why. Two browser lanes hold it: the browser
offers the window's own project and nothing else, and recording a path keeps the one row.

The projects screen needed no change at all: it already renders whatever
`List<RecentProject>` the store returns and calls `onOpenRecentProject`, so one row is a
screen with one row.

## Booting the page, and the one error it still throws

`flutter-web-build` compiles the target and `flutter-browser` runs units in it; neither
mounts the app. `scripts/run_browser_boot.sh` does: it serves `build/web`, opens it in
Chrome from `/__boot_probe.html` — a wrapper page in the same origin that listens for the
app's `error` and `unhandledrejection` events and writes a verdict into its own DOM,
because `--dump-dom` is the only channel a headless CLI run has — and reports two things:
whether a view mounted, and whether the page threw on the way up.

Measured on Debian 13 with Chromium:

```
BOOT mounted errors=1 :: error: Uncaught  @ http://127.0.0.1:47395/main.dart.js:7127
```

That was the first finding: the engine mounted and the app drew, with one uncaught error
whose message was empty and whose stack was empty. Making the probe install its listener
*inside a copy of the page* (before `flutter_bootstrap.js` runs) and report through
`console.log` instead of the DOM named it:

```
Unsupported operation: StdIOUtils._getStdioOutputStream
  at Object.bKS (main.dart.js:8186)
```

Two lines in `apps/or_app/lib/main.dart` were the cause, and both were reasonable-looking:

1. `stderr.writeln(...)` inside a `catch` — a browser has no stdio stream, so the *error
   handler* threw. That is why the message was `Uncaught ` with nothing in it: the
   original error was lost inside the report of it.
2. `createCoreGateway().setGraphicsPreference(...)` was called on every platform. A page
   has no render device to open and no backend to prefer, so it now runs under
   `if (!kIsWeb)`. Asking anyway is what made line 1 fire on the normal path.

Reports are `debugPrint` now: the same destination on a desktop, and a channel that
exists in a browser. The gate runs the lane as **`flutter-browser-boot`** after
`flutter-web-build`, and on Debian 13 it reports
`the page mounted its view with no uncaught error`.

An in-process lane was tried first — `@TestOn('browser')`, `pumpWidget(OrApp(...))` — and
abandoned for a measured reason: the browser runner hides the failure behind "Test failed.
See exception logs above", `tester.takeException()` returns null, and `print` from the lane
does reach the tool's output (all eight pumped frames printed) while the error does not.
It also failed at *teardown*, not at mount, which is consistent with the probe: the tree
mounts, then something asynchronous throws.

Two suspects worth bisecting next, both reachable from the boot path:
`apps/or_app/lib/shell/app_shell.dart:378` (`widget.exportCapabilityCache ?? ExportCapabilityCache()`)
and `apps/or_app/lib/main.dart:185` (`workspaceReader: workspaceReader ?? readWorkspaceFromBridge`,
whose default names a bridge function a browser does not have).

## The first press, and the four methods it named in order

Pressing the browser's one row did nothing: `_openProjectLocation` began with
`_checkFileLifecycleAvailable()`, whose picker `isSupported` is false in a browser, so the
press was refused with a sentence about project storage. The row is not a file — it is the
session the window already has open — so the shell now attaches for a row with no path:
`openProject('')`, then `_startProject(session, '', notice: null)`, and the file lifecycle
below it (picker, recovery inspection, recency) is skipped for that case.

Driving the real `OrApp` against a replay host, then letting the shell say what it wanted,
named the rest in order rather than by guess:

| What broke | What it wanted |
|---|---|
| `Symbol("watch")` | `/api/events` — `watch()` now maps the host's announcements into `ProjectHostEvent` |
| `Symbol("watchMediaArtifacts")` | nothing: the surface does not announce artifacts, so the stream is empty and the gap is named |
| `Symbol("previewTick")` | `/api/preview/state` — the page follows the *window's* playhead instead of owning a second clock |
| timeline error | `timeline.markers` — a page with no marker route drew a timeline with no markers |

`listTimelineMarkers` is the fifth read model (fixture `apps/or_app/test/fixtures/timeline-markers.json`,
one "Chapter one" marker at 2/1), with a Rust contract lane and four Dart lanes (the marker's
label and exact time, an announcement becoming the window's event, a frame this build does
not understand being skipped, and artifacts being a named gap rather than a throw).

`apps/or_app/test/the_shell_reaches_the_host_test.dart` holds the whole path: press the row,
`/api/session` is asked, the editor draws the host's project, and the timeline loads. It is a
**VM** lane, so it runs on all three hosts — the browser boot lane could not have made these
assertions without a driver.

## The transport's clock, measured before it was believed

`editor_viewer_panel.dart:441` ticks `previewTick` on a **16 ms** timer. Over the surface
each tick is an HTTP request the host answers on one thread, so the shell lane counted
them: **122 reads in 2 s** of pumped frames, for a playhead the window's runtime only
advances when it renders.

Two floors in `previewTick` now, and a lane that counts both:

- one read in flight at a time — six ticks issued before a slow read answers make **one**
  request and six callers get its answer;
- at most one read per **32 ms**. 33 ms was tried first and measured as **20 reads a
  second**, not 30: a tick landing a microsecond early is served from the cache, so the
  next read is the *third* tick. 32 ms is exactly two ticks, and the lane asserts 30 reads
  for 60 ticks rather than "fewer than 60".

The clock is injectable (`@visibleForTesting DateTime Function() now`) because the rate is
a fact about a clock, not about wall time in a test runner.

## The picture, which needed three things at once

The page followed the playhead and drew nothing. Three separate reasons, each measured:

1. **The state route did not carry `content_end` or `frame_rate`.** The viewer's own rule
   is `preview?.contentEnd == null` → placeholder, so a browser sat on *"Drag a clip to
   the timeline to preview it"* over a project that has clips. `PreviewStateSnapshot`
   gained `content_end_{numerator,denominator}` and `frame_rate_{numerator,denominator}`
   (`crates/or_web/src/server.rs`), written as `{ "numerator": N, "denominator": D }` or
   null by `rational_json`, and `HostFrameRelay::state` fills them from
   `PlaybackSnapshot.content_end` / `.frame_rate`.
2. **The page had no way to ask for bytes.** `RemoteProjectTransport` only decodes JSON,
   so a second interface `RemoteBinaryTransport` carries `getBytes(path)`; only
   `WebSurfaceTransport` implements it, through `Response.arrayBuffer()` — decoding a PNG
   as text replaces every byte that is not valid UTF-8, which hands the image decoder a
   picture that is not the one the host drew.
3. **The viewer only knew a texture.** `previewFramePng` is the ninth routed read;
   `RustProjectGateway` throws `UnsupportedError` for it on purpose (the desktop binds the
   runtime's texture, which is cheaper), and `EditorViewerPanel._refreshStill` is skipped
   whenever `_textureId != null`. Its failures are silent: this is the fallback of the
   fallback, and the placeholder below the stage already names the state.

Lanes: `apps/or_app/test/remote_preview_frame_test.dart` (the host's bytes arrive
unchanged — PNG signature asserted — the query carries numerator/denominator/max_width, a
JSON-only transport says `WEB_FRAME_UNREADABLE` instead of returning nothing, and an
unpaced programme reports both fields as absent); `crates/or_web/tests/server.rs`
`a_frame_request_answers_png_bytes` (status 200, `Content-Type: image/png`, body identical
to `apps/or_app/test/fixtures/preview-frame.png`); and the shell lane now asserts the
still is on the stage and the empty-viewer sentence is gone.

## The three write verbs, and the one table that owns their sentences

The page could read nine models and could save, and nothing else. `rename`, `undo` and
`redo` came from `RemoteProjectGateway.noSuchMethod`, so `Ctrl+Z` — the shortcut the
window teaches on its own header — threw `UnsupportedError` after the editor had already
drawn. That is the shape of a product that looks finished and does nothing.

1. **The command channel was already there.** `crates/or_web/src/server.rs:351` serves
   `POST /api/command` by handing the envelope to the same `host.application` the window
   uses, and `crates/or_web/tests/server.rs` already proved a rename through it edits the
   live project. What was missing was Dart: three verbs, each a command id and its
   arguments — `project.rename` with `{"name": …}`, `history.undo` and `history.redo`
   with `{}`.
2. **The revision comes from the answer, not from a second read.** `after_revision` is
   recorded before the action returns, so the second command in a row is written against
   the revision the first one produced (`[7, 8]` in the lane). A page that guessed would be
   refused as stale after its own first edit.
3. **A refusal is thrown, not folded into a failed action.** The first version caught
   `ProjectGatewayException` and returned `ProjectActionResult(succeeded: false, message:
   error.message)`, and `apps/or_app/test/gateway_refusal_surface_test.dart` failed on it
   by name — that lane exists because the same code has read two ways in two places before.
   The shell's own arm (`apps/or_app/lib/shell/app_shell.dart:4383`) already catches a
   gateway refusal, clears the busy flag and asks `projectErrorMessage` for the sentence the
   code owns, so the catch here was a second voice and was removed.

Lanes: `apps/or_app/test/remote_write_actions_test.dart` (four: the rename envelope, the
two history verbs and their revisions, a refusal that keeps its code, and an envelope with
no `null` in it — the host's `deny_unknown_fields` refuses one); and
`apps/or_app/test/the_shell_reaches_the_host_test.dart` now presses `Ctrl+Z` after the
project is attached and asserts the host received exactly `['history.undo']`. Deleting the
`undo` override answers `Expected: ['history.undo'] / Actual: []`, which is the red proof.

## The transport, and the six speeds the window offers

With the picture drawn and the write verbs routed, the page still could not move: `Space`
called `previewPlay`, `previewSeek` and `previewPause` on a gateway that answered them from
`noSuchMethod`, so playback on the page was a thrown exception inside a `_run` that shows a
sentence. The host had the runtime the whole time — `/api/preview/frame` already seeks it —
and nothing could say "play".

1. **One route, five verbs.** `POST /api/preview/transport` with
   `{"action": "play" | "pause" | "seek" | "step" | "speed"}`, parsed in
   `crates/or_web/src/server.rs::preview_transport`. A verb the window does not have is
   refused by name (`WEB_INVALID_TRANSPORT`), a seek with no position is `WEB_INVALID_TIME`,
   a speed with no number is `WEB_INVALID_SPEED`.
2. **The answer is the state, not an acknowledgement.** `state_json` is one builder used by
   both `GET /api/preview/state` and the transport route, so a page that just seeked to 7/2
   is told where the runtime actually drew (5/1 in the lane) rather than parroting the
   request back.
3. **The six speeds are the window's set.** `set_speed` takes a rate, and the relay maps
   0.25/0.5/0.75/1/1.5/2 and refuses anything else with `INVALID_PREVIEW_SPEED` — a page
   that invented a seventh speed would be a second product with a different idea of what a
   speed is.
4. **A refused verb keeps its code on the page too.** `_previewStateFrom` raises a body that
   carries `code` before it reads a position, so "the host refused that speed" is not
   rewritten into "the host did not say where its playhead is".

Lanes: `crates/or_web/tests/server.rs::a_transport_action_reaches_the_relay_and_answers_where_it_now_stands`
(play/seek/step reach the handler in order, the body is the state route's shape, and the
position is the runtime's 5/1 rather than the requested 7/2) and
`::a_transport_request_that_names_nothing_is_refused_by_name` (400 for an unknown verb, a
seek without a position and a speed without a number; 409 with the host's own code when the
handler refuses); `apps/or_app/test/remote_preview_transport_test.dart` (three: every verb is
one POST to the one route with the arguments the window would send, the answer is the
position the host drew, and a refused speed keeps `INVALID_PREVIEW_SPEED`); and the shell
lane now presses `Space` after the project is attached and asserts the host's transport was
driven at all with only the window's own verbs — before this the press reached
`noSuchMethod` and the list was empty (`Expected: non-empty / Actual: []`).

## The first edit: a drag in the timeline

Two verbs, and the reason they are worth naming: a page that can draw a project, play it
and rename it still cannot change a cut. `timeline.clip.move` takes `{clip_id, track_id,
timeline_start}`, `timeline.clips.move` takes `{track_id, clip_ids, delta}`, and both go
through the command channel the window uses — a group drag is ONE command because five
would cost five undos and could stop half-applied.

`_timeArguments` writes `{numerator, denominator}` and nothing else: the core's
`RationalTimeArguments` is `deny_unknown_fields`, so one extra key is a refusal rather than
something quietly ignored.

Lanes: `apps/or_app/test/remote_write_actions_test.dart` gained two — the move names the
window's own command id and carries exactly `{clip_id, track_id, timeline_start}`, and three
clips travelling together are one `timeline.clips.move` with a delta. And a cross-language
guard: `crates/or_web/tests/server.rs::every_command_id_the_browser_gateway_sends_is_one_the_core_publishes`
scans `apps/or_app/lib/project/remote_project_gateway.dart` for the ids it names and requires
each one in `or_core::command_catalog()` — a typo there is not a compile error, it is
`UnknownCommand` at runtime, long after the gesture. **Proven red** by renaming
`TIMELINE_CLIPS_MOVE_ID` to `timeline.clips.shift`: `the browser gateway sends
'timeline.clips.move', which the core does not publish`.

What is NOT shown: the drag itself is not driven in `the_shell_reaches_the_host_test.dart`.
The clip is not drawn under `ValueKey('timeline-clip-<id>')` in that harness, and rather
than guess at the gesture the lane stops at the verbs; the window's own drag is covered by
the editor's widget lanes against the Rust gateway.

## Delete and trim, and the two arguments that are easy to get wrong

`timeline.clip.delete` takes `{clip_id}` and `timeline.clip.trim` takes
`{clip_id, edge, timeline_time, ripple?}`. Two details decided the shapes rather than taste:

- `TimelineTrimEdge` is `#[serde(rename_all = "lowercase")]`, so the page sends `"start"` or
  `"end"`; `Start`/`End` would be refused by `deny_unknown_fields` with `InvalidArguments`,
  which on a page reads as "the host refused the edit".
- `ripple` is sent ONLY when the caller asked for it. The core's field is `#[serde(default)]
  ripple: bool`, so an absent key is the plain trim — sending `ripple: false` would be the
  same edit spelled two ways, and a page that always sent it could not be told apart from one
  that never did.

Lanes: `apps/or_app/test/remote_write_actions_test.dart` — a delete names `{clip_id}` alone,
and a trim sends `"edge": "end"` with `{numerator, denominator}` and no `ripple` key unless
the gesture asked for one (`"edge": "start"` with `"ripple": true` in the second half).

`timeline.clip.split` was the third of the family and is routed below, because it needed an id
the page could not name yet.

## The browser lane on the Windows host, measured instead of declared

The Windows gate had been red for four revisions on `flutter-browser`, and the lane had
been switched off on that host by setting `OR_BROWSER_LANES=0` — a declaration, in the
environment, that a lane nobody re-measured could quietly stop running for a real reason.

The measurement: `apps/or_app/test/browser_canary_test.dart` asserts `1 == 1` and carries
`@TestOn('browser')`. On the Windows host at `3463c075` and again at `cd9b9ca0` it answers

```
File modified during build. Build must be rerun.
00:00 +0: loading C:/Users/hp/or-verify/apps/or_app/test/browser_canary_test.dart
00:00 +0 -1: loading … [E]
  Failed to load "test\browser_canary_test.dart": Connection closed before test suite loaded.
00:00 +0 -1: Some tests failed.
```

With a lane whose only assertion is `expect(1, 1)`, that is a statement about the host and
not about the product. `scripts/local_gate.sh` therefore runs the canary first: exit status
78 means "this host cannot load a browser suite at all", and the report says
`"skipped": ["flutter-browser"]` with `"status": "partial"`. A canary that passes and a lane
that then fails is a real failure — which is what the two other hosts get, since Debian and
macOS run all five files.

The canary is also the first file the lane list runs (alphabetically and deliberately), so a
hand-run `scripts/run_browser_lanes.sh` states the host-level reason before the product
lanes fail one by one.

The first version of that branch only recognised exit 78 and let every other status fail the
gate, which is what the Windows run at `445e787d` then reported: `"status": "failed"`,
`"skipped": ["flutter-browser"]`. The cause was the third shape of the same host problem — the
canary printed `File modified during build. Build must be rerun.`, then hung until the 300 s
bound killed it, so the script carried `timeout`'s 124. A lane that asserts `1 == 1` cannot
report a product failure whatever its exit status, so any canary failure now means
"this host cannot load a browser suite"; only status 1 (the lane list came back empty) still
fails the gate.

## The id a browser has to make itself

`timeline.clip.split` takes `new_clip_id` from the caller: the window generates it in Rust
(`ClipId::generate()` in `crates/or_app_bridge/src/api/timeline.rs`), and a page has no Rust.
The ids are UUID version 4 values validated as v4 (`validate_v4` in
`crates/or_core/src/project.rs`), so a page that generated anything else would answer
`INVALID_CLIP_ID` at runtime — a refusal that reads like a permissions problem rather than a
wrong generator.

`apps/or_app/lib/support/uuid_v4.dart::uuidV4([Random? random])` is 16 random bytes with the
version nibble and the RFC 4122 variant set, formatted 8-4-4-4-12. Not a package: one
function, one rule, and a lane that pins the bits beats a dependency that would have to be
kept in step with the core's validation.

Lanes: `apps/or_app/test/uuid_v4_test.dart` (200 generated ids match the v4 pattern; a fixed
byte source formats as `00010203-0405-4607-8809-0a0b0c0d0e0f`, which is the version and
variant bits and nothing else; 1000 calls are 1000 distinct ids) and
`apps/or_app/test/remote_write_actions_test.dart::a split carries a fresh version 4 clip id
for the second half` (the split half keeps `c1`'s id, the new one matches the pattern, the time
is exact, and the argument set is exactly three keys).

This is the generator `timeline.marker.add`, `timeline.track.add` and
`timeline.sequences.create` will need too, so those are glue rather than a decision.

## Markers, once the generator existed

The three marker verbs were the first test of whether the generator was the real blocker:
`timeline.marker.add` takes `{marker_id, timeline_time, label}`, and with `uuidV4()` in hand
that is a map, not a decision. Rename takes `{marker_id, label}` and delete `{marker_id}`;
neither moves a marker's time, which is what makes them safe on a page where two surfaces
can name the same marker.

Lanes: `apps/or_app/test/remote_write_actions_test.dart::the three marker verbs: one
generated id, one label, one removal` — the three ids in order, a marker id that matches the
v4 pattern the core validates, an exact time, and exactly two keys for the rename and one for
the delete.

## A link, and the id the page must not invent

`linkTimelineClips` looked like the smallest of the remaining methods and is the one with a
trap in it. `TimelineClipsLinkArguments` is `{clip_ids, link?, unlink}`; `link` is an
`Option<LinkId>` the core fills in itself when the request omits it. A page that minted its
own `LinkId` would be inventing an identifier the project then has to validate, and a refused
one would leave the group half-made — so the browser sends `{clip_ids, unlink}` and nothing
else, exactly like the window, which also lets the core decide.

`unlink: false` is sent rather than omitted because it is one of the two gestures, not a
default: the same command both joins and leaves, and leaving clears the WHOLE group the named
clips belong to (a clip left naming a group of one is a state validation refuses). One key
that says which of the two happened is cheaper than two commands that could disagree.

Lane: `apps/or_app/test/remote_write_actions_test.dart::a link leaves the group id to the
core, and says which way` — the command id, exactly `{clip_ids, unlink: false}` for a join and
`{clip_ids: ['c-1'], unlink: true}` for a leave, and no `link` key in either. **Proven red** by
removing the override: `Unsupported operation: Symbol("linkTimelineClips") is not routed to
the host yet` from `remote_project_gateway.dart` `noSuchMethod`.

The id guard added for the clip verbs covers this one without an edit:
`timeline.clips.link` is published (`crates/or_core/src/application/mod.rs:27`), so
`crates/or_web/tests/server.rs::every_command_id_the_browser_gateway_sends_is_one_the_core_publishes`
answers for it too, and 34 of that file's tests pass.

## Three track verbs, and the one that has two schemas

`timeline.track.remove` is `{track_id}` and `timeline.track.move` is `{track_id,
to_index}`: a track's place is its index, so a reorder moves the track and everything on
it without renaming anything. `timeline.track.add` is the awkward one twice over — it
takes `{track_id, kind}` because the engine does not mint a track id for this command, and
it is the only command in the catalogue that accepts two schema versions:

```rust
let schema_supported = if descriptor.id == TIMELINE_TRACK_ADD_ID {
    matches!(envelope.schema_version, 1 | 2)
} else {
    envelope.schema_version == descriptor.schema_version
};
```

`crates/or_core/src/application/types.rs:422` answers with `schema_version: 2`, so the page
sends 2 as well: schema 1 predates the track state that arrived with the command, and a
page that sent 1 would be writing a project that reads back with a different state shape
than it asked for.

The id is the page's to make, which is what `uuidV4()` was added for earlier. `TrackKind`
is `#[serde(rename_all = "lowercase")]`, so `kind.name` is the wire spelling and no table
is needed.

Lanes: `apps/or_app/test/remote_write_actions_test.dart::an added track carries a v4 id and
schema 2` (the command id, `schema_version: 2`, `kind: 'audio'`, a v4 `track_id`, and
exactly two keys) and `::a removal names the track, and a move names where it lands`.
**Proven red** by removing the overrides:
`Unsupported operation: Symbol("addTimelineTrack") is not routed to the host yet`.

## The mixer, where a write has to read first

`timeline.track.set_state` is the command behind every mixer control — mute, solo, lock,
visibility, the fader, the pan, the bus, the share, the tap — and its argument is a WHOLE
`TrackState`:

```rust
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackState { locked: bool, visible: bool, muted: bool, solo: bool, … }
```

`deny_unknown_fields` plus a whole-state replacement means a page that sent only the field
whose control moved would erase the grade, the bus and the share beside it. The window's
own path already reads the track first for this reason (`merged_track_state` in
`crates/or_app_bridge/src/api/timeline.rs`), and the CLI does the same; the browser has no
file to read, so it asks the host for `timeline.tracks` and merges against that answer
rather than against the page's last drawn model. One extra query per track write is the
price of not losing the fields nobody touched.

The flags decide WHICH value each field carries, not whether it is sent:
`updateEffects`/`updateBus`/`updateSend`/`updateSendPreFader` mean "the caller restated
this", and the host's own rules were mirrored verbatim — a track that leaves a bus has its
share zeroed and its tap cleared (the state validation refuses a share with no bus, and a
tap that taps nothing), and a track that joins a bus without naming a share is all the way
in (`10_000`), because `0` would mean the group hears nothing.

The one thing the page cannot do is invent a grade. An effect is stored tagged:
`{"kind": "brightness", "parameters": {"amount_milli": -200}}`, and the parameter names
belong to the engine — brightness takes an i16 `amount_milli` where contrast takes a u16 of
the same name and a blur takes a radius. `EffectReference::from_wire_values` is how the
window's path rebuilds one from flat values, and it lives in the core. Rather than a second
copy of that table in Dart, `ProjectTrackEffect` now carries the `parameters` map it READ,
and a write hands that map back verbatim. An effect the app built itself has no map, and
`setTimelineTrackState` refuses by name instead of guessing:

```
WEB_EFFECT_NOT_RESTATED — the page can restate a grade it read from the host, but not
invent one: "glow" arrived without the parameters the engine stores
```

That is a real limit and it is written down rather than hidden: a browser page can change
mix levels and switches on a track that has a grade, and cannot yet add a grade of its own.

Lanes: `apps/or_app/test/remote_track_state_test.dart` (5) — a mute toggle restates the
grade, the bus and the pre-fader tap it read; a restated grade is tagged and its bypass
becomes one bit (`bypassed: 1`); an invented effect is refused by name with nothing sent;
leaving a bus zeroes the share and clears the tap; joining one without naming a share is
`10_000`. `apps/or_app/test/remote_timeline_tracks_test.dart::a grade the host stored is
read back with its parameters` covers the decoder, which had been dropping `effects`
entirely. **Proven red** twice: merging against defaults instead of the host's answer gives
`Expected: [{'kind': 'brightness', 'parameters': {'amount_milli': -200}}] / Actual: []`
("a fader move must not erase the grade beside it"), and dropping the decoder's `effects`
read gives `Bad state: No element`.

`test/fixtures/timeline-tracks-graded.json` is a real body: a project whose one video track
carries a brightness grade, a −600 millidecibel fader, a named bus, a 40 % send and a
pre-fader tap, printed by `or timeline tracks --project … --json` on 2026-12-10.

## Four small writes, and the difference between null and absent

`timeline.marker.move` is `{marker_id, timeline_time}`: a marker's time is its identity on
the timeline, so moving one keeps the id and the label and changes neither.

The other three are the sequence's own settings, and two of them carry a shape worth
naming. `TimelineSequenceSetFrameRateArguments` and `TimelineSequenceSetCanvasArguments`
read an OPTION OF AN OPTION:

```rust
// The outer option records key presence; the inner option represents clearing.
#[serde(default, deserialize_with = "deserialize_nullable_field")]
sequence_frame_rate: Option<Option<RationalRate>>,
```

So "this sequence follows the project's rate" and "do not touch the rate" are different
commands that a plain nullable field cannot tell apart. The page therefore always sends the
key and uses `null` for the cleared control, which is the only way back to inheriting.

`timeline.master.set` takes `{master: {gain_millidecibels, ceiling_millidecibels}}`
together, because a gain and its limiter are one stage; `ceiling_millidecibels: null` means
no limiter, which is a different mix from a ceiling of zero and is sent rather than omitted.
`timeline.sequence.set_shutter` is the simple one: `{fraction_basis_points}`, where 0 closes
the shutter and 5000 is the 180-degree one a camera person names.

Lanes: `apps/or_app/test/remote_write_actions_test.dart::a moved marker keeps its id and
sends only a new time`, `::a cleared frame rate sends null, not a missing key` (the cleared
control still carries the key, as null), `::a cleared canvas sends null under the same key`
and `::a shutter is a number of ten-thousandths, and the master is one stage`. **Proven red** by removing the frame-rate override:
`Unsupported operation: Symbol("setTimelineSequenceFrameRate") is not routed to the host
yet`.

## The first clip write, and the two tags the answer and the command disagree about

`timeline.clip.update` is the only way to change a clip's settings and it takes the whole
clip. The architecture note written before this change
(`docs/architecture/clip-writes-from-the-browser.md`) chose the cheapest of its three
routes — round-trip the clip document — and this is the first control family through it: a
clip's gain, pan, fade in, fade out and noise reduction, which is four numbers and two times
under one `settings.value.audio` map.

Two shape differences had to be bridged, and both turned out to be one line each rather
than a table:

- The answer tags the content — `{"media_id": …, "source_range": …, "type": "media"}` —
  while `ClipContent` is externally tagged, so the command wants `{"media": {…}}`. The
  translation is `{type: t, …rest}` → `{t: rest}`, which works for a content kind this
  build has never heard of: nothing is dropped and nothing is guessed.
- The answer writes the settings as `{kind, value}` where `ClipSettings` wants
  `{kind: value}`. The same idea, and the reason `ProjectTrackEffect.parameters` was the
  right precedent one level up.

Everything else round-trips verbatim, and the lane proves it by comparing the sent
`crop`, `transform`, `opacity`, `effects`, `transition_in` and `transition_out` against the
fixture's own maps rather than against expectations written by hand.

The stages the panel can also set — EQ, compressor, echo, the two curves, hum removal,
de-essing, de-reverb, the reverb, the chorus, the pitch shift — are refused by name
(`WEB_CLIP_AUDIO_STAGE_NOT_RESTATED`) rather than dropped: a write that silently lost a
stage would be a mix that changes with no message, which is the same sentence this surface
already uses for a bus it cannot parse.

Lanes: `apps/or_app/test/remote_clip_audio_test.dart` (3) — the audio half reads back from
the clip the host pages (including a zero fade's `0/1` precision); a gain change sends the
content under its variant key, the settings under their kind, and every untouched visual
field byte-identical; an EQ write is refused by name with nothing sent. **Proven red**
twice: sending the content verbatim gives `Expected: ['media'] / Actual: ['media_id',
'source_range', 'type']`, and emptying the stage guard lets the refused write through
(`Actual: <Instance of 'Future<ProjectActionResult>'>`).

## A time is a BigInt, and JSON will not carry one

Every routed command that names a moment — clip move, trim and split, the three marker
verbs, the transport's seek, and a clip's fades — sends `ProjectRationalTime`, whose
`numerator` is a `BigInt` because a project's numerator can exceed a 32-bit int. `dart:convert`
refuses a `BigInt` outright:

```
JsonUnsupportedObjectError: Converting object to an encodable object failed:
Instance of '_BigIntImpl'
```

Nothing caught it for six commits: each lane inspected the map that was *about to be* posted,
where the `BigInt` looked exactly like what the lane expected. The page would have thrown at
`jsonEncode` inside `WebSurfaceTransport.post`, on the first edit, with a sentence about an
encodable object rather than about a time.

The conversion now lives at the one door every command and query goes through — `_wire` in
`remote_project_gateway.dart`, applied when the envelope's `arguments` are built — so no
caller can forget it and no lane can pass while the wire would fail. `_wireValue` walks maps
and lists, so a time nested inside a clip's content or a track's state is converted too.

Lane: `apps/or_app/test/remote_write_actions_test.dart::a time goes on the wire as a number
JSON can carry` encodes the recorded body the way the transport does and asserts the
numerator arrives as an `int`. **Proven red** by removing the conversion: the lane reports
`Expected: return normally / Actual: <Closure: () => String> / Which: threw
JsonUnsupportedObjectError`. Four existing lanes changed their expectations from
`BigInt.from(5)` to `5` for the same reason — the number on the wire is a number.

## One gesture, three commands, one order

`setSequenceOutput` gives a sequence its canvas, rate and shutter. The bridge does it as three
wrapper commands in a fixed order and stops at the first refusal
(`crates/or_app_bridge/src/api/timeline.rs:2020`), because a half-applied set is a state a
person did not ask for and could not undo in one step. The page mirrors that order and that
stop rather than inventing its own: canvas, then rate, then shutter.

Two things the page learned while mirroring it:

- the bridge re-reads the host's revision between writes (`expected_revision.max(current)`)
  because its caller's number goes stale after the first command. The page does not need that
  dance: `command()` already takes the revision from each answer, so the second and third
  wrapper commands carry the fresh number without a read.
- asking for nothing is not an edit. The bridge answers with the project view and sends
  nothing; the page answers with the summary and sends nothing, and the lane asserts the host
  received no body at all.

A half-stated canvas or rate is refused before anything travels
(`WEB_SEQUENCE_SHAPE_INVALID`), the same rule as `createTimelineSequence`.

Lanes: `apps/or_app/test/remote_sequences_test.dart` (one gesture is three commands in the
bridge's order, with revisions 7 → 8 → 9 and no stale number; asking for nothing sends
nothing; half of one shape is refused before anything is written). **Proven red** by deleting
the override: `Unsupported operation: Symbol("setSequenceOutput") is not routed to the host
yet`.

## Listing and making a sequence

`listProjectSequences` is the query `project.sequences`
(`crates/or_core/src/application/types.rs:1423`) and answers
`project_sequences: [{id, name, tracks, clips, sequence_frame_rate?, sequence_canvas?}]`
(`types.rs:2828`), measured with `or timeline sequences --json` on 2026-12-10. The counts
travel with the names because a panel that showed names alone would make a person open each
sequence to learn which has content, and both shape fields are optional because a sequence
that inherits the project's rate and canvas has none of its own.

`createTimelineSequence` sends `timeline.sequences.create` with `{sequence_id, name,
frame_rate, canvas}`. Two choices worth stating:

- the id is the page's (a v4), even though the command answers with the id it used: two
  sources for one name is the defect this repository keeps finding.
- a half-stated shape is refused HERE, before it travels (`WEB_SEQUENCE_SHAPE_INVALID`), with
  the same rule the bridge applies on the other side: a canvas is two numbers because a window
  has two fields, and the other half would be a number nobody typed. The lane asserts the
  host received nothing.

Lanes: `apps/or_app/test/remote_sequences_test.dart` (the list is names with their size and
the shapes are optional; creating names, rates and sizes it; a half-stated shape is refused
before it reaches the host). **Proven red** by deleting the overrides:
`Unsupported operation: Symbol("listProjectSequences") is not routed to the host yet`.

## The two shapes a clip write speaks, and the pages that guessed wrong

`timeline.clip.update` restates the whole of a clip: `{clip_id, timeline_duration, content,
settings}` (`crates/or_core/src/application/types.rs:602`). The page had been building both
halves in the WRONG shape since the first clip write landed, and its own lanes passed because
they asserted the same wrong shape:

| half | what the page sent | what the type serialises | why |
|---|---|---|---|
| `content` | `{"media": {…}}` | `{"type": "media", …}` | `ClipContent` is INTERNALLY tagged (`#[serde(tag = "type")]`, `crates/or_core/src/timeline.rs:516`) |
| `settings` | `{"visual": {…}}` | `{"kind": "visual", "value": {…}}` | `ClipSettings` is ADJACENTLY tagged (`#[serde(tag = "kind", content = "value")]`, `crates/or_core/src/timeline.rs:4700`) |

Both are now emitted in the type's own shape (`_contentArguments` / `_settingsArguments` in
`apps/or_app/lib/project/remote_project_gateway.dart`), so every write that restates a clip —
`setTimelineClipReversed`, `setTimelineClipFrozen`, `setTimelineClipPlaybackRate`,
`setTimelineClipAudio`, and the new text update — sends a body the engine accepts.

The mistake was found by reading the serde attributes while routing `updateTimelineTextClip`,
not by a test: a Dart lane can only assert what the page builds, and no lane had ever put a
page body through a real engine. `crates/or_core/src/timeline.rs`
`a_clip_write_speaks_the_tagged_shapes_this_type_serialises` now pins the contract where it
lives — it round-trips both types, and asserts the wrapped forms are REFUSED.

## Closing the project, from the page

`close` had 26 call sites and no route: every way a person leaves a project ended in
`noSuchMethod`. It needed a host session surface rather than a route over an existing call,
because teardown lives with the owner of `LiveProjectHost` — `SharedProjectHost` exposed only
`application`, `describe` and `borrowed_host`.

The surface is small because the IPC layer already knew the policy:
`SharedProjectHost::close_shared` (`crates/or_ipc/src/live_host.rs:519`) is
`LiveProjectHost::shutdown_with_recovery_policy` (`:338`) minus the IPC server, which a shared
handle does not own. A dirty project is REFUSED (`UNSAVED_CHANGES`) rather than silently
dropped, a permitted discard also removes this session's recovery snapshot, and every surface is
told once (`ProjectHostEventKind::SessionClosing`) so none reports the end as something that
happened TO the project. A second close answers `SessionClosing`, because `lock_open` already
refuses a state that is closing.

`POST /api/close` (`crates/or_web/src/server.rs:605`) takes
`{discard_unsaved, discard_recovery_checkpoint}` and defaults BOTH to false: an empty body is
what a caller sends when it has not thought about losing work, so it asks for the safe thing.
A refusal is 409 with `WEB_UNSAVED_CHANGES` / `WEB_SESSION_CLOSING` — the codes the rest of the
surface already uses — so a page can tell "you must decide" from "try again later".

The page's `close` posts and reports what the host said; a refusal throws rather than returning
quietly, because a project that did NOT close must not look closed.

Proven on both sides. Rust: `crates/or_web/tests/server.rs::closing_a_dirty_project_is_refused_until_the_caller_permits_the_loss`
(dirty → 409 `WEB_UNSAVED_CHANGES`; permitted → 200 `{"closed":true}`; second close → 409
`WEB_SESSION_CLOSING`; `/api/save` afterwards → 503, so the session really is closing). Dart:
`apps/or_app/test/remote_close_test.dart` (the flags travel; a refusal keeps the project open
and names the reason; the session is read first). **Proven red** by deleting the override:
`Unsupported operation: Symbol("close") is not routed to the host yet`.

## An intermittent Windows failure, recorded so nobody chases it blind## An intermittent Windows failure, recorded so nobody chases it blind

The Windows gate at `85722850` failed on the Rust suite with one lane:

```
---- an_audio_window_decoded_alone_matches_a_continuous_decode stdout ----
thread 'an_audio_window_decoded_alone_matches_a_continuous_decode' panicked at
crates\or_media\tests\software_decode.rs:1028:9:
assertion `left == right` failed: window 5 decoded a different number of samples
  left: 0
 right: 3200
```

It has not reproduced. At the same revision on the same host, measured afterwards: the single
lane passed 3/3 alone, and the WHOLE `software_decode` suite (27 lanes) passed 5/5
(`test result: ok. 27 passed; 0 failed`). So this is an intermittent, not a regression from any
commit in this session — the change under that gate was documentation only.

What it is NOT: a budget refusal (the assertion is about sample count, and the failure is ZERO
samples for a 1600-frame window, not a short one) and not a missing fixture (the other 26 lanes
read the same file in the same process).

What to try first if it comes back: run the suite five times as above and compare, then look at
`collect_audio` (`crates/or_media/tests/software_decode.rs:846`) — it stops as soon as the worker
thread reports finished, so a window seeked while the host is loaded is the shape of the suspect.
The fixture is `LONG_FIXTURE`, the window is 1600 frames at 48 kHz.

## The surface row describes the page it is in## The surface row describes the page it is in

Settings → General → Remote (web) shows a switch and an address. On the page there is nothing to
ask the host: the socket that delivered the document IS the surface that row is about. So the
answer comes from `Uri.base` (`webSurfaceOriginOf`,
`apps/or_app/lib/support/web_surface_origin.dart`) rather than from a route — an origin like
`http://127.0.0.1:8737/#/apps` names host `127.0.0.1`, port `8737` and address
`http://127.0.0.1:8737`.

Two details that keep it honest:

- a document that did NOT arrive over HTTP (`file://`, the desktop window, a `flutter test`
  harness) answers `ProjectWebSurfaceState.stopped()`. Pretending otherwise would light the
  switch in a window that is not serving anything, which is the exact lie the row exists to
  prevent.
- `connections` is zero because a page cannot count the other viewers. A number it cannot know is
  better left at zero than invented.

`startWebSurface` and `stopWebSurface` are refused by name (`WEB_SURFACE_IS_THIS_PAGE`): a page
cannot bind a second socket, and it cannot release the one it is being served from. The window's
own contract says a repeat start reports the running surface
(`apps/or_app/lib/project/project_gateway.dart:4335`), but that contract assumes the caller can
honour the host and port it was handed — the page cannot, and reporting the address already in
use would look like the request worked.

Lane: `apps/or_app/test/remote_web_surface_test.dart` (an origin names its host, port and
address, including the default ports; a `file://` document reports stopped; both verbs are
refused by name). **Proven red** by deleting the three overrides: `Unsupported operation:
Symbol("webSurfaceState") is not routed to the host yet`.

## Keyframes live inside the settings## Keyframes live inside the settings

A clip's animation is not a field of its own: it is `settings.value.animation.<channel>
.keyframes` in the clip's stored settings. Measured on 2026-12-10 by adding one opacity
keyframe and reading the clip back — the clip carried ELEVEN channel objects and ten of them
were empty, so a channel nobody touched is an empty list rather than an absence.

That makes the read cheap (`getTimelineClipAnimation` walks the entry the clip write path
already reads) and the write a restate: `updateTimelineClipAnimation` swaps the `animation`
object inside the settings the project holds and sends the whole clip, because
`timeline.clip.update` replaces `content` and `settings` together. All eleven channels are
written on the way out, for the same reason the engine writes all eleven on the way in — a
reader that had to special-case a missing channel would be reading a shape the engine never
produces.

The easing words are the six the CLI takes: `linear`, `ease_in`, `ease_out`, `ease_in_out`,
`ease_out_back`, `ease_out_bounce`. Anything else decodes as `linear`, which is the engine's own
default.

A clip whose settings are the audio half is refused by name (`WEB_CLIP_NEEDS_VISUAL`) rather
than answered with an empty animation, because "no keyframes" and "this clip has no picture"
are different facts.

Lane: `apps/or_app/test/remote_clip_animation_test.dart` (a clip's keyframes come back channel
by channel, untouched channels as empty lists; a write swaps the animation inside the settings
it read and keeps the rest; an audio clip is refused by name). **Proven red** by deleting the
two overrides: `Unsupported operation: Symbol("getTimelineClipAnimation") is not routed to the
host yet`.

## The sequence panel's own read## The sequence panel's own read

`sequenceTimeline` was recorded as "blocked on a read". It was not: `project.sequence.timeline`
(schema 1) answers the whole held sequence — rate, canvas, shutter, markers, tracks with their
FULL `TrackState`, and their clips — because a nested programme arrives in one answer and has no
second query (`SequenceTimelineView`, `crates/or_core/src/application/types.rs:2796`). What the
page had to add was decoding, and three joins the answer does not carry:

- a media clip's NAME: the media page's own URI through `mediaDisplayName`
  (`apps/or_app/lib/screens/editor_media_preview.dart:129`), the same derivation the bridge
  applies host-side (`crates/or_app_bridge/src/api/project.rs:1574`);
- whether that media has sound: any stream whose `kind` is `audio`, from the same page;
- a compound clip's sequence NAME: `project.sequences`, read ONLY when some clip draws a
  sequence (the lane asserts that read does not happen otherwise).

Three defaults are the engine's, not the page's, and are read from `TextFormatting::DEFAULT`
(`crates/or_core/src/timeline.rs:825`): size 48 000 milli-points, opacity 10 000 basis points,
line height 1 320 permille (`DEFAULT_TEXT_LINE_HEIGHT_PERMILLE`, `:767`) — and a caption with no
stated anchor sits at the bottom (`CAPTION_DEFAULT`, `:842`). A field the engine omits IS the
default, so an absent `playback_rate`/`reversed`/`frozen` is read as exactly that.

`animated` is not a flag on the wire: it is true when any channel of
`settings.value.animation.<channel>.keyframes` is non-empty, which is how the engine writes it
(measured 2026-12-10 by adding an opacity keyframe and reading the clip back).

Lane: `apps/or_app/test/remote_sequence_timeline_test.dart` (a sequence arrives whole with
tracks, clips, markers and the fader it holds; a caption with no stated anchor sits at the
bottom and the sequence-name join does not run; an answer with no sequence is
`WEB_SEQUENCE_UNREADABLE`). **Proven red** by deleting the override: `Unsupported operation:
Symbol("sequenceTimeline") is not routed to the host yet`.

## A sequence's clips are not the root's## A sequence's clips are not the root's

`updateSequenceTextClip` and `setSequenceTrackState` read first. That sounds obvious and is the
whole point: a sequence's tracks and clips live in `project.sequence.timeline` (schema 1) and
NOT in `timeline.tracks`/`timeline.clips`, so a page that looked a sequence clip up on the root
would either find nothing or — worse — find a root clip with the same id and rewrite it.

Both writes therefore walk the sequence's own document: `_sequenceClipEntry` finds the clip's
raw maps, `_sequenceTrackState` finds the track's `state` and decodes it with the same
`_trackState` the root read uses. Then the ordinary restate rule applies — only the edited
fields are replaced, the stored `settings` travel back untouched, and the write goes out as one
`timeline.sequences.command` wrapper.

A clip or track the sequence does not hold is refused by name (`TIMELINE_CLIP_NOT_FOUND`,
`TIMELINE_TRACK_NOT_FOUND`) before anything travels, which is also what stops a mistyped id from
being applied to the root timeline.

Lane: `apps/or_app/test/remote_sequence_restate_test.dart` (a sequence clip write starts from
the sequence and restates it; a sequence track write keeps the pan the person did not touch
while changing the gain; a clip the sequence does not hold is refused by name). **Proven red**
by deleting the two overrides: `Unsupported operation:
Symbol("updateSequenceTextClip") is not routed to the host yet`.

## Changing a text clip's words## Changing a text clip's words

`updateTimelineTextClip` reads the clip's own entry, replaces only `content.text` and
`content.formatting`, and sends the stored `settings` back untouched — the same "restate what
you read" rule `_setContentFlag` follows one level down. A clip the host holds as something
else is refused by name (`WEB_TEXT_KIND_MISMATCH`) before anything travels, so a media clip
cannot be overwritten with words.

The formatting wire names are measured (`or timeline set-text` + `or timeline clips --json`,
2026-12-10): `font` ∈ `bundled_inter|be_vietnam_pro`, `weight` ∈
`regular|medium|semibold|bold`, `alignment` ∈ `start|center|end`, `anchor` ∈
`top|center|bottom`, `color` = `{red, green, blue, alpha}`, a background carries its opacity in
its colour's alpha, and `line_height_permille` / `letter_spacing_milli_points` travel with the
rest because `TextFormatting` replaces itself rather than merging.

Lane: `apps/or_app/test/remote_text_clip_test.dart` (a text update restates the clip it read
and replaces only the words, settings and transform included; a clip the host does not hold as
text is refused by name and only the read travelled).

## An insert names its own clip

`insertTimelineClip` puts a piece of a media file on a track through `timeline.clip.insert`.
Three things about the body are the engine's, and the page copies them rather than choosing:

- the new clip's id comes from the page (`uuidV4()`), because the answer says which revision
  the project reached, not which id it made. A page that let the engine name it could not
  select what it just inserted.
- `source_range` travels as the project stores it — `{start, duration}`, NOT `{start, end}`.
  Measured against a 64/125 s file, a one-second span answers
  `a clip cannot use more of its source than the source has`, which is the engine comparing the
  span to the file rather than a shape problem.
- `mode` is passed through untouched (`insert` keeps the target range free, `overwrite`
  replaces it) and is omitted entirely when the caller did not state one, because the engine's
  default is `Insert` and a page that sent `insert` explicitly would be asserting a choice
  nobody made. `overwrite_split_clip_id` is likewise absent unless given.

Lanes: `apps/or_app/test/remote_insert_clip_test.dart` (an insert names its own v4 clip and
carries the span the project stores; a stated mode and split id travel as the engine words
them, and neither key exists when unstated). **Proven red** by deleting the override:
`Unsupported operation: Symbol("insertTimelineClip") is not routed to the host yet`.

`insertTimelineCompoundClip` was NOT routed with it: it is `timeline.clip.insert_content` with
`ClipContent::Compound { sequence_id }` AND `ClipSettings::Visual(VisualSettings::default())`
(`crates/or_app_bridge/src/api/timeline.rs:758`), which means writing out the whole default
settings document. That is the same reason the text inserts wait.

## Snapping is a question, and the answer names the edge

`resolveTimelineSnap` is a query (`timeline.snap`, schema 2). Snapping reads the timeline's
own edges and markers, so a page that computed it would need the same edges and would
disagree the moment one moved. The shapes are from `or timeline snap --json` on 2026-12-10:

```json
{"timeline_snap": {"moving_anchor": "none", "raw_target_time": {...},
  "resolved_target_time": {...}, "snapped": false, "target_kind": "none",
  "target_time": {...}}}
```

and the optional `target_track_id` / `target_clip_id` / `target_marker_id` appear only when
something was caught. `target_kind` is the part that matters to a person: "snapped" alone
cannot say whether a clip is about to align with the timeline's zero, another clip's start or
end, or a marker. The wire names are `TimelineSnapOperation`'s own snake_case (`move`,
`trim_start`, `trim_end`) and `TimelineSnapTargetKind`'s (`none`, `timeline_zero`,
`clip_start`, `clip_end`, `marker`).

The lane also pins a body detail worth having: a move with no target track sends NO
`target_track_id` key rather than a null, because the envelope's `Option` is
`skip_serializing_if`-free and a null would be a third state the engine never asked for.

`moveSequenceClips` came with it: one `timeline.clips.move` for the group, not one per clip,
because a page that sent N moves would leave a half-moved selection behind its first refusal.

Lanes: `apps/or_app/test/remote_snap_test.dart` (a snap is a query and the answer names the
edge; an unsnapped answer names none; an answer with no snap block is `WEB_SNAP_UNREADABLE`)
and `apps/or_app/test/remote_sequence_clips_test.dart` `a group move is one command, not one
per clip`. **Proven red** by deleting the overrides:
`Unsupported operation: Symbol("resolveTimelineSnap") is not routed to the host yet`.

## One alias table for a profile's name

`GET /api/export/size-bound?profile=&width=&height=&quality=&frames=&frame_rate_numerator=&frame_rate_denominator=`
answers `{"bound": <number or null>}` from `or_core::export_size_bound`. Reaching it needed
one change in the core rather than a second table in the route: the bridge's
`export_size_bound` carried the alias list (`mp4` | `mp4_h264_aac`, `webm` | `webm_vp9_opus`,
`ffv1` | `mkv` | `matroska_ffv1_pcm_s16le`, `wav` | `wav_pcm_s16le` | `audio`,
`png` | `png_sequence` | `sequence`), and a route that repeated it would be wrong the first
time either side moved. The table is now `or_core::ExportProfile::parse` and
`or_core::ExportQuality::parse` (`crates/or_core/src/application/types.rs`), and the bridge's
function delegates to them — same behaviour, one statement.

An unpublished profile is `400 WEB_INVALID_PROFILE` naming the five that exist, rather than a
defaulted profile: a caller who wrote `prores` learns which names the build publishes.
`null` stays an answer (`frames == 0`, `crates/or_core/src/hardware.rs:207`), because a shape
that cannot be bounded is not a zero-byte file.

Lanes: `crates/or_web/tests/server.rs::a_size_bound_answers_the_engine_s_number_and_its_null`
(the engine's own number, verbatim comparison; the `null` case; the refused name) and
`apps/or_app/test/remote_export_status_test.dart` (the exact path; `null` rather than zero;
the host's refusal). **Proven red** by deleting the override:
`Unsupported operation: Symbol("exportSizeBound") is not routed to the host yet`.

## Export is the host's job, so the page can only ask

The routes were already there — `/api/export/start`, `/api/export/status`,
`/api/export/cancel` all go through `application(request, context)`
(`crates/or_web/src/server.rs:486`) — so what was missing was the page's side of the body.
The surface already speaks `ApplicationRequest`, tagged `kind`/`request`
(`crates/or_core/src/application/mod.rs:312`), and `ExportRequest` is tagged
`operation`/`request` inside it (`crates/or_core/src/application/types.rs:3303`), so the
client sends

```json
{"kind": "export", "request": {"operation": "status", "request": {"project_id", "project_instance_id", "job_id"}}}
```

— the types' own serde tags, not a second shape invented at the call site. The answer is
`{"kind": "export", "result": {"succeeded", "error_code", "message", "job"}}`, and `job` is
ABSENT (`ExportResponse::job: None`, `crates/or_core/src/application/mod.rs:269`) when the
host refused before starting one — so every job field falls back to empty and the refusal's
own code and sentence are what a caller reads. The lane asserts that case explicitly, because
it is the one where a page showing "job  started" would be inventing a job that never existed.

`startExport` is deliberately NOT routed yet: it needs a destination the page chooses and a
file the host writes, which is the product decision recorded in
`docs/architecture/remote-web-shares-the-window.md` ("export host-side + download"), not a
mechanical route.

Lanes: `apps/or_app/test/remote_export_status_test.dart` (a status ask is the application
request shape; a cancel asks on its own route; a refusal that never started a job keeps its
own code and shows no id). **Proven red** by deleting the overrides:
`Unsupported operation: Symbol("exportStatus") is not routed to the host yet`.

## Markers inside a sequence, and the id a page has to keep

`addSequenceMarker`, `moveSequenceMarker`, `renameSequenceMarker` and
`deleteSequenceMarker` walk through the same wrapper. The bridge makes the marker id with
`or_core::MarkerId::generate()` (`crates/or_app_bridge/src/api/timeline.rs:1382`) because an
FRB call cannot answer with it; the page makes its own, which it must, because a page that
never learned the id could not rename or move the marker it just made.

`timeline.marker.add` takes `label` and `timeline_time` with the id; `move` takes the id and
the new time; `rename` takes the id and the label; `delete` takes the id alone. The lane
asserts all four in one pass so a copy-paste of one argument map into the wrong verb shows up
as a wrong map rather than as a plausible one.

Lane: `apps/or_app/test/remote_sequence_clips_test.dart` `a marker inside a sequence carries a
v4 id the page made`. **Proven red** by deleting the four overrides:
`Unsupported operation: Symbol("addSequenceMarker") is not routed to the host yet`.

## A track added to a sequence is named by the page

`addSequenceTrack`, `removeSequenceTrack` and `moveSequenceTrack` walk through the same
wrapper. One difference from the bridge is deliberate: `crates/or_app_bridge/src/api/timeline.rs:2150`
makes the track id with `or_core::TrackId::generate()` because an FRB call cannot answer with
an id as well as a result, while a page can — and the page needs the id to know which row it
just asked for. So the page generates a v4 id, exactly as its root `addTimelineTrack` does,
and the lane asserts the id is a v4 rather than asserting a value.

`moveSequenceTrack` sends `to_index` and nothing else: the engine renumbers the rest, and a
page that sent its neighbours' positions would be writing a layout the engine owns.

Lane: `apps/or_app/test/remote_sequence_clips_test.dart` `a track added inside a sequence is
named by the page` (add → move → remove, the three inner ids, `kind: "audio"`, a v4
`track_id`, `to_index`, and the bare `track_id` for a removal). **Proven red** by deleting the
three overrides: `Unsupported operation: Symbol("addSequenceTrack") is not routed to the host
yet`.

## A sequence edit is a wrapper, not the root verb with an extra key

Eight sequence clip verbs (`moveSequenceClip`, `removeSequenceClip`,
`rippleDeleteSequenceClip`, `trimSequenceClip`, `splitSequenceClip`, `slipSequenceClip`,
`rollSequenceClip`, `slideSequenceClip`) take the same arguments as their root twins and
differ only in which timeline they act on. Measured from
`crates/or_app_bridge/src/api/timeline.rs:2973`: the sequence is named OUTSIDE the inner
command, in the wrapper's own arguments —

```json
{"sequence_id": "…", "command": {"command_id": "timeline.clip.move", "arguments": {…}}}
```

— sent as `timeline.sequences.command`, and the wrapper carries the INNER command's
`schema_version` rather than publishing one of its own (`run_sequence_command` copies it from
`CommandEnvelope::remove_timeline_sequence(..).schema_version`, which is
`OPERATION_SCHEMA_VERSION = 1` in `crates/or_core/src/application/mod.rs:62`). The wrapper is
the door a scoped operation walks through, not a second operation with a life of its own, so
`_sequenceCommand` takes the inner id and arguments and nothing else.

One implementation for eight verbs, because a page that sent the inner command directly would
edit the ROOT timeline: same arguments, wrong sequence, and nothing in the answer would say
so. The lane therefore asserts the wrapper id eight times before it asserts anything else,
then each inner id in order, then each argument map — including that a ripple which is off
travels as an ABSENT key rather than as `false`, and that a split's `new_clip_id` is a v4 id
the page generated.

Lanes: `apps/or_app/test/remote_sequence_clips_test.dart` (every verb is the wrapper with the
inner id inside it; a ripple that is on travels as true). **Proven red** by deleting the
helper and the overrides: `Unsupported operation: Symbol("moveSequenceClip") is not routed to
the host yet`.

## Three ids and one question: does a refusal reach the caller?

`renameTimelineSequence`, `removeTimelineSequence` and `removeMedia` are commands whose
subject is an id the engine resolves. The page never restates a sequence — it would have to
invent tracks it never read — and never predicts a refusal: the set of clips that draw a
sequence is not something the page holds.

Measured while writing the lane: a refused command answers HTTP 409 with `{code, message}`
and no `result` (`crates/or_web/src/server.rs:530`), and `WebSurfaceTransport._send` turns a
non-2xx into `ProjectGatewayException(decoded code, decoded message)`. So the question these
overrides have to answer is only whether they swallow it. They must not, and the lane asserts
the engine's own `SEQUENCE_IN_USE` and sentence arrive at the caller — a lane that had
asserted a `ProjectActionResult` with `succeeded: false` was wrong about the shape and was
corrected rather than the code, because `_actionFromCommand` reports success for any answer
that carries a `result` and a refusal carries none.

Lanes: `apps/or_app/test/remote_sequence_verbs_test.dart` (a rename sends an id and a name;
both removals send the id alone; a refusal reaches the caller). **Proven red** by deleting
the overrides: `Unsupported operation: Symbol("removeTimelineSequence") is not routed to the
host yet`.

## The three trim verbs: one id and one signed time

`slip`, `roll` and `slide` differ in what they move — the source window inside a clip, the
boundary after it, or the clip with its neighbours' boundaries — and agree in what they send:
`{"clip_id", "delta": {"numerator", "denominator"}}`. The engine clamps the result to what the
clip holds and what its neighbours allow, so the page sends the signed time and no clamping
of its own: pre-clamping would be second-guessing a boundary the page cannot see.

One implementation (`_trimFamily`) because three empty-bodied overrides that each built the
same map would be three chances to write `delta` wrongly, and the lane asserts all three ids
in one pass.

Lane: `apps/or_app/test/remote_clip_verbs_test.dart` `the three trim verbs send one id and one
signed time` — three ids in order, the same arguments three times, `-3/2` on the wire as
numbers. **Proven red** by deleting the overrides:
`Unsupported operation: Symbol("slipTimelineClip") is not routed to the host yet`.

## A duck and a ripple delete: two verbs that send what the engine needs and no more

Neither is a whole-document restatement: the engine reads the clip from the project, so the
page sends an id — and, for a duck, the amount and the voice track. The one conversion the
window does in Dart is decibels to millidecibels (`duckDecibels * 1000`, the same arithmetic
`rust_project_gateway.dart` performs before the bridge sees the call), and a duck that
reached the host as decibels would be a thousand times too deep. The lane asserts
`-12 → -12000` for that reason.

`timeline.clip.ripple_delete` carries `{"clip_id"}` alone: the engine moves the clips after
the deleted one by its length, and a page that sent new positions would be computing a
layout the engine already owns.

One thing measured while writing the lane rather than assumed: the SECOND write of a page
expects the revision the first one produced (7 then 8), because the gateway follows the
host's answer rather than the revision the page drew. A lane that asserted `[7, 7]` failed
and was corrected, not the code.

Lanes: `apps/or_app/test/remote_clip_verbs_test.dart` (millidecibels for a duck; one id for
a ripple delete; the revision follows the host). **Proven red** by deleting both overrides:
`Unsupported operation: Symbol("duckTimelineClip") is not routed to the host yet`.

## Two switches, one key each

`reversed` and `frozen` live inside a media clip's `content`, beside the source range they
change, and `timeline.clip.update` replaces the whole clip — so each write reads the clip the
project holds, patches one key, and sends the document back. Measured on 2026-12-10: the
`timeline.clips` answer carries both keys ONLY when they are true, so a decoder that treated
absence as a missing fact would drop them; the patch writes the key (`false` included), and
the engine reads both shapes the same.

The lanes assert the patch is narrow: `content.media.source_range` and
`content.media.media_id` travel as the host wrote them, `timeline_duration` is the host's own
number, and `settings.visual.audio.gain_millidecibels` (-300 in the fixture) survives — a
write that rebuilt settings from a default would silently reset a clip's audio. A clip whose
`content.type` is not `media` is refused as `WEB_CLIP_FLAG_NEEDS_MEDIA` with nothing sent,
because restating a text clip through the media arm would replace what it holds.

Lanes: `apps/or_app/test/remote_clip_flags_test.dart` (a reverse switch restates the clip
with one key changed; a freeze switch patches the other key and carries no reverse; a text
clip is refused by name and sends no command). **Proven red** by deleting both overrides:
`Unsupported operation: Symbol("setTimelineClipReversed") is not routed to the host yet`.

## One credit rule, two surfaces

The export dialog shows the lines a project's media owes. The window computed them in
`or_app_bridge::asset_library_credits`; the page needed the same answer, and copying the rule
would have put a legal fact in two languages. The rule moved to
`or_core::credit_lines` (deduplicated, in the order asked for, an id nobody holds skipped —
the bridge's existing behaviour, restated once), the bridge now delegates to it, and
`GET /api/credits` pages the media library exactly as the bridge does and answers the lines.

`Vec<String>` of the catalogue's own `attribution` wording, so nothing is rebuilt: a page
that composed "Click — CC0-1.0" itself would be the second statement this is trying to avoid.

Lanes: `crates/or_core/src/asset_catalog.rs` `credit_line_tests` (dedupe, order, an id the
catalogue does not hold, and the empty case), `crates/or_web/tests/server.rs::a_project_s_credits_are_the_lines_the_catalogue_owes_for_its_media`
(the route answers 200 with an empty list for a project that owes nothing — nothing owed is
not a failure), and `apps/or_app/test/remote_credits_test.dart` (the host's lines in the
host's order; an empty list stays empty; an answer in an unknown shape is
`WEB_CREDITS_UNREADABLE` rather than being read as "owes nothing"; a refusal keeps its own
code and sentence). **Proven red** by deleting the override:
`Unsupported operation: Symbol("projectAssetCredits") is not routed to the host yet`.

## The catalogue is the build's, so the page reads it from the build

The library panel is the first surface moved off a direct binding call. `app_shell` reached
the catalogue through `rust.searchAssetLibrary` — one of 86 `rust.` calls outside the bridge
gateway, measured on 2026-12-10 — which a page cannot make at all, so the library would show
an empty catalogue in a browser beside a full one in the window with nothing to explain the
difference.

`GET /api/assets?query=&kind=&commercial_only=` answers the entries `or_core::search_assets`
answers, with all sixteen fields the bridge's view carries; an empty query matches
everything and an unknown kind filters NOTHING, which is the bridge's own rule ("a stale
spelling in a saved query should show the library, not an empty one the person cannot
explain"). The page decodes the twelve fields its `AssetEntry` model keeps, and
`CoreGateway.searchAssets` is where both implementations now meet — `RustCoreGateway` maps the
bridge's view, `WebCoreGateway` reads the route, and the mapping moved out of `app_shell`
rather than being copied into a second place.

Lanes: `crates/or_web/tests/server.rs::the_catalogue_answers_the_page_with_the_entries_the_window_reads`
(every entry, the twelve keys the page reads, a kind that filters, a stale kind that does
not) and `apps/or_app/test/core_gateway_web_test.dart` (`the catalogue a page shows is the
host's, entry for entry`; `a search asks the host to narrow it, not the page`; `a host that
answers no list is refused by name`). **Proven red** by deleting the override:
`Unsupported operation: Symbol("searchAssets") reads this machine, and the surface does not
publish it yet`.

Measured while writing it: `Uri.encodeQueryComponent` writes a space as `+`, and the host's
`percent_decode` (`crates/or_web/src/http.rs:161`) decodes `+` back to a space — so the two
ends agree, but only because that decoder handles `+`. A lane asserts the exact path, so a
future switch to `%20` on either side is visible.

## The distance to a target, computed where the samples are

The loudness correction is the first routed verb that is a *measurement*: the page receives
frames, not samples, so `GET /api/preview/loudness?target=broadcast|streaming` asks the host.
The answer is `{"correction": null}` when the meter has heard nothing worth measuring — not
zero, because a programme with no audible content has no distance to a target and "already
on target" would be a lie about a mix nobody heard — and a named refusal when the host has no
meter at all (`WEB_LOUDNESS_UNSUPPORTED`), when the target is not one `or_core::LoudnessTarget::parse`
takes (`WEB_INVALID_TARGET`, 400), or when the project cannot be read (`WEB_MIX_UNREADABLE`,
whose message is a sentence because a person reads it in the panel).

The arithmetic and the sentence are the engine's — `or_core::correction_for` and
`or_core::correction_summary` — and `HostFrameRelay::loudness_correction` reads the master's
own range from the project (`timeline.sequence.settings`) rather than remembering it, which is
what the window's `preview_loudness_correction` does. So the page and the window cannot
disagree about one mix, and there is no second wording to drift.

The Dart enum gained `wireName` (`broadcast`, `streaming`): the two spellings
`or_core::LoudnessTarget::parse` accepts, pinned by
`apps/or_app/test/remote_loudness_test.dart::both targets are the spellings the engine parses`.
`toWire()` maps to the FRB view and was not usable from the page — the alternative was a
string literal at each call site, which is the copy this repository keeps finding.

Lanes: `remote_loudness_test.dart` (a correction is the host's numbers and the engine's
sentence; both targets; nothing measured is null; a refusal keeps its code),
`crates/or_web/tests/server.rs::a_loudness_read_reaches_the_relay_and_names_the_target_it_was_asked_about`
and `::an_unmeasured_mix_and_an_unknown_target_are_two_different_answers`. **Proven red** by
deleting the override: `Unsupported operation: Symbol("previewLoudnessCorrection") is not
routed to the host yet`.

## The meters, and a seek that would have thrown before it left the page

Clearing the meter holds is the first routed verb that is not a command: the page cannot
measure samples it never receives, so `/api/preview/meters` reaches the host's own
`preview_reset_meters` and answers the body `GET /api/preview/state` answers — one decoder
for the playhead and the meters, because they describe the same session. `HostFrameRelay::reset_meters`
walks the runtime's reset and then asks `Self::state()`, so a reset and a read cannot
describe different sessions; a runtime without meters refuses by name
(`WEB_METERS_UNSUPPORTED`), and a host with no runtime at all answers the older
`WEB_PREVIEW_ABSENT` — the two are not the same fact.

Writing that route put the transport's own bodies under the same lens as the commands, and
the seek was still carrying a `BigInt`:

```
Expected: {'numerator': 7, 'denominator': 2}
  Actual: {'numerator': BigInt:7, 'denominator': 2}
Expected: return normally
  Actual: <Closure: () => String>
   Which: threw JsonUnsupportedObjectError:<Converting object to an encodable object failed: Instance of '_BigIntImpl'>
```

Three hundred lines above, `1721910d` had put the same conversion at the door every command
and query walks through; the transport had a second door. `_driveTransport` now sends
`_wire(body)` and the lane encodes the recorded body with `jsonEncode` rather than reading
it — a lane that reads a map cannot see this class of defect, which is why the seek passed
six commits of review while being unable to reach the host.

Lanes: `apps/or_app/test/remote_preview_transport_test.dart::a seek is a body JSON can
encode` and `::a meter reset is its own route and answers the state shape`; Rust
`crates/or_web/tests/server.rs::a_meter_reset_reaches_the_relay_and_answers_the_state_route_s_shape`
and `::a_meter_reset_without_meters_is_refused_by_name`.

## A rate, and the length the engine checks against it

`updateTimelineClipPlaybackRate` is the second control family through the same route, and it
carries a constraint the audio family did not: the engine validates that a clip's
`timeline_duration` equals `source_range.duration × denominator / numerator` and refuses the
write when the two disagree —

```rust
|| playback_rate.apply(clip.timeline_duration).ok() != Some(source_range.duration())
```

(`crates/or_core/src/application/timeline.rs`). So the page computes the length in exact
integers and reduces it rather than sending a guess. Measured against the CLI on 2026-12-10:
a source span of `1/2` at rate `2/1` writes `1/4`, and at rate `1/2` writes `1/1` — both are
what `a/2 × den/num` reduced gives.

Lanes: `apps/or_app/test/remote_clip_audio_test.dart::a playback rate writes the length the
engine will check` (the exact duration, the rate under the content's `media` key, the source
span untouched) and `::a rate on a clip that holds no media is refused by name`.
**Proven red** by sending the source span as the length: `Expected: {'numerator': 1,
'denominator': 4} / Actual: {'numerator': 1, 'denominator': 2}`.

## What this does NOT show

Nothing in a browser has loaded. `main.dart` skips `RustLib.init()` there, and the
web gateway factory throws until a transport exists, so a web build today is a
page that fails on purpose. The stores that use `dart:io`
(`PersistentRecentProjectStore`, `session_restore`, `path_provider` directories)
compile but throw when touched. Stage S2 — running `scripts/ui_scenarios/*.json`
against the web build — is what will decide whether "the same UI" is true.

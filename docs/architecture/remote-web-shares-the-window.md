# The browser should run the same UI, not a second one

Last reviewed: 2026-12-09

Status: proposal, with the measurements that scope it. Nothing here is shipped.

## The request

> The web remote should use the whole interface and feature set of the main app —
> not its own UI, and not a second editor.

That is the right target, and the current surface is neither: it is a purpose-built
page (2 539 lines: `crates/or_web/src/server.rs` 750, `http.rs` 516, `lib.rs` 21,
`assets/app.js` 700, `assets/app.css` 471, `assets/index.html` 81) that re-draws a
timeline, a viewer frame, a media list and an inspector, and offers a handful of
editing verbs. Every desktop feature it lacks — import, export dialog, captions,
effects, motion, transcripts, settings, the assistant — is missing because the page
never had it, not because the core cannot do it.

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

## The wrong road, named so it is not taken

`flutter_rust_bridge_codegen` can generate web/wasm bindings, and doing that would
make the build compile. It would also give the browser **its own Rust core and its
own copy of the project** — a second editor, with two revisions of one file and no
single authority. The request explicitly excludes that, and so does this plan.

The web build must not import `rust_project_gateway.dart` or `or_app_bridge` at all;
on web the gateway is the remote one, and the host is the only writer.

## Staged plan

**S1 — the app compiles for web against a remote gateway.**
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
journeys, so nothing is dropped silently.

## Decisions S1 cannot make by itself

Three features cannot become browser-native, and each needs an answer that keeps the
host as the only writer:

- **Import.** A browser file picker yields bytes in the sandbox, not a path on the
  host. Either upload the bytes (`/api/upload` + the existing media import command) or
  offer "import on the host" and let the person pick in the desktop window.
- **Export.** Every export destination is a host path. The browser can ask the host to
  export to a remembered folder and then download the result, or the dialog can say
  the destination is chosen on the host.
- **Capture.** Voice recording and the motion rasteriser run on the host; the browser
  can only ask for them and wait.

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

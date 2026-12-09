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

## What blocks it today (measured 2026-12-09)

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

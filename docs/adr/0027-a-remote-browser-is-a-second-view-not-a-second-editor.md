# A remote browser is a second view, not a second editor

**Status:** Accepted (2026-12-08); amended 2026-12-20 (the intermediate hand-written
presentation was retired and the original Flutter application compiled for Web is
served again, with the Web-only Files/upload/download/low-data work inside Flutter).

## Context

An OR window is bound to the machine it runs on. A person editing a project that
lives on a Debian box has no way to look at the same timeline from a laptop across
the room or from a phone on the VPN, and the alternative — export, copy, open the
copy — forks the project and every edit made in either place is lost to the other.

Three routes were on the table:

- **A second editor in the browser.** A TypeScript build that reads `project.json`
  and re-implements tracks, clips, trims and the render. This is the thing every
  local-first editor eventually regrets: the timeline rules exist once, in Rust,
  and a second implementation of them drifts. It also needs a build step, a
  framework and a bundler in which the UI could be anything.
- **A screen stream.** Ship pixels of the desktop window over HTTP. No forks, no
  second rules — but a video of an editor cannot select a clip, and the upstream
  bitrate makes scrubbing worse than useless over a VPN.
- **The browser as a client of the core.** The page draws a toolbar, a viewer and a
  timeline from the answers Rust already gives the app, and every edit it makes is
  a `CommandEnvelope` or `QueryEnvelope` dispatched into the same validated path
  the desktop window and the CLI take.

## Decision

A browser is a **second view of one live project**, served by a crate that owns no
project logic.

`crates/or_web` listens on a socket and dispatches. Its routes are a transport
selection: `POST /api/query` and `POST /api/command` carry the application's own
envelopes, and `POST /api/save`, `/api/export/*`, `/api/motion/materialize` and
`/api/transcription/*` are the app's other doors, unwrapped. It holds no model of
a track or a clip and knows no timeline rule.

The shared handle is `or_ipc::SharedProjectHost`, one `Arc<Mutex<LiveProjectHostState>>`
behind both the desktop window's `LiveProjectHost` and the server. A command from a
browser therefore lands on the same session the window has open, publishes the same
`ProjectHostEvent`, and shows up in the window through the subscription it already
had — one revision counter, one undo history, one dirty flag. `GET /api/events`
re-serves those events as SSE so the browser learns about an edit the window made.

Two things a browser needs that no other client does are answered beside the
envelopes, and both relay rather than implement:

- **Media bytes.** `GET /api/media/<id>/stream` resolves the id through the project's
  own `media.get` and serves the file its `MediaSourceRef` names, honouring a single
  byte range. The file stays on the host; export still writes where the host writes.
  A browser never receives a path it can ask the core to open — it receives bytes and
  a content type.
- **Preview frames.** `GET /api/preview/frame` asks the application's
  `PreviewRuntime` to seek the shared session and relays the resulting RGBA as PNG.
  The renderer, the GPU context and the PNG encoder stay in `or_app_bridge`; the
  server sees a trait object (`PreviewFrameHandler`) and nothing else, so `or_web`
  never links the renderer or a GPU library.

The page is the original Flutter application compiled for Web
(`apps/or_app`, built with local CanvasKit and staged into `data/web`), not a second
UI implementation: its layout, widget hierarchy, navigation, panels, viewer,
timeline, inspector, menus and touch/desktop layouts are the window's own. The
earlier hand-written intermediate `index.html`/`app.css`/`app.js` client was retired
on 2026-12-20 once the Flutter Web surface was restored and the Web-only host/device
file, low-data, PWA and shared-workspace work was integrated into Flutter.

The surface is off until a person turns it on, in Settings → General → Remote (web).
Host and port are configurable; the default binds `0.0.0.0:8737`, so a peer on the
tailnet or VPN reaches it without further setup.

## Consequences

- There is no authentication. The surface is opt-in, it says so in Settings, and the
  person who enables it chooses the interface. This is a deliberate scope call for a
  local-first tool serving its owner's own network, not an oversight: the door grants
  what the CLI on the same machine already grants, and it is not opened by default.
- Because the door is a transport, a browser edit is validated, permission-checked and
  revision-checked exactly like a window edit. A stale tab gets `409` with the current
  revision rather than silently overwriting.
- A second view costs one more connection and one SSE subscriber on the host's
  existing event channel. There is no second project session.
- `or_web` is a workspace member with no renderer, GPU or Flutter dependency, so a
  future headless host could serve a project without the desktop shell.
- The frame relay does not queue: a slow client misses a frame and asks again, which
  is the same latest-wins rule the viewer texture adapter already enforces.
- Linux only in this branch. macOS and Windows are untouched, and the crate is
  gated to desktop targets at the bridge.

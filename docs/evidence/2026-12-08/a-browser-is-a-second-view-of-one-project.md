# A browser is a second view of one project

**Date:** 2026-12-08
**Host:** Debian 13, i5-13500T, UHD 770, `/dev/nvme0n1p2`
**Branch:** `feat/web-surface-debian`, thirteen commits on top of `9d017235` (eleven
of them already in `main`; the branch itself is two documentation commits ahead)
**Scope:** Linux only in this branch; no macOS, no Windows, no push/tag/release

## What was built

One toggle in Settings → General → Remote (web) starts an HTTP server beside the live
project. The server owns no project logic: every non-asset route dispatches the
application's own `ApplicationRequest` into `or_ipc::SharedProjectHost`, the same
`Arc<Mutex<LiveProjectHostState>>` the desktop window holds (ADR 0027).

| Piece | Path |
|---|---|
| HTTP parse/write, byte ranges, content types | `crates/or_web/src/http.rs` (516 lines) |
| Socket, route table, SSE, embedded assets | `crates/or_web/src/server.rs` (730 lines) |
| Page | `crates/or_web/assets/{index.html,app.css,app.js}` (76 / 403 / 486 lines) |
| Shared host handle | `crates/or_ipc/src/live_host.rs` (`SharedProjectHost`, 135 added lines) |
| Toggle, frame relay, address choice | `crates/or_app_bridge/src/api/web_surface.rs` (336 lines) |
| Settings row | `apps/or_app/lib/screens/web_surface_panel.dart` (244 lines) |

## Verification

| Lane | Command | Result |
|---|---|---|
| HTTP unit | `cargo test -p or_web --lib` | 11 passed |
| Socket integration | `cargo test -p or_web --test server` | 22 passed |
| Shared host | `cargo test -p or_ipc` | 13 + 11 + 4 passed |
| Bridge wiring | `cargo test -p or_app_bridge --test web_surface` | 8 passed |
| Settings row | `flutter test test/settings_screen_test.dart` | 6 passed |
| Whole window | `flutter test test/widget_test.dart` | 328 passed |
| Static analysis | `dart analyze lib test` | No issues found |
| Repository gate | `bash scripts/check-repo.sh` | passed (1926 tracked files) |
| Refusal sentences | `cargo test -p or_app_bridge --test refusal_sentences` | 15 passed |
| Rust formatting / lints | `cargo fmt --all -- --check`, `cargo clippy -p or_web` | clean |
| Dart formatting | `cd apps/or_app && dart format --output=none --set-exit-if-changed .` | 0 changed (352 files) |
| Acceptance gate | `bash scripts/acceptance.sh` | `PROJECT_ACCEPTANCE=PASS`, 8 UNVERIFIED lanes named |
| Linux UI preflight | `python3 scripts/run_linux_ui_preflight.py` | passed in the first acceptance run (71 s, exit 0); the second run reported `[Errno 11] Resource temporarily unavailable` because another lane held `/tmp/aeh-native-ui-1000.lock`, which this lane reports as UNVERIFIED rather than a pass |

## The three defects the browser found in the served page

Each was invisible to the socket lanes — the route answered 200 in all three cases —
and each was found by driving the page in Chrome over the DevTools protocol and
reading the DOM it actually produced.

1. **Queries were read off the envelope.** `POST /api/query` answers
   `{"kind":"query","result":{…}}`; the page read `result.media_page` as if the reply
   were the result. Every list drew its empty state. Measured: a project with two tracks
   rendered `This sequence has no tracks.` and `rows: 0`. Fixed by peeling `result` once
   in the `query` helper; asserted by
   `the_query_route_answers_the_envelope_the_page_unwraps`
   (`crates/or_web/tests/server.rs`).

2. **The media library asked for a page larger than the core serves.**
   `media.list` with `limit: 500` is refused with `INVALID_ARGUMENTS`, not truncated:
   `crates/or_core/src/application/mod.rs:63` caps it at `MAX_MEDIA_PAGE_SIZE = 100`.
   The library now pages to `next_offset`, and the same lane asserts the refusal so the
   page size cannot drift back.

3. **The ruler's last tick widened the page.** The tick at 100 % is
   `transform: translateX(-50%)`, so half its label hangs past the right edge: measured
   `document.documentElement.scrollWidth` 1629 against `innerWidth` 1600, and the only
   overflowing box was `SPAN.tick`. `overflow: hidden` on `.timeline-ruler` clips it, as
   the desktop ruler does.

Then a demo project with real media (`tiny_h264_aac.mp4`, imported through the app's
own `import_media`) found three more in the page's *reading* of the core's models, none
of which the empty project could show:

4. **`source.uri` is a string, not an object.** The page read `item.source.uri.path`,
   which is undefined for a `local_file`, so the timeline labelled every clip with the
   literal `clip` and the library fell through to the same word. Measured: a clip of
   the fixture drew `clip` while `media.item` named the file. One `mediaName(item)`
   reader now serves both, and decodes a percent-encoded `file://` URI.
5. **A stream says `kind`, not `type`.** `renderMedia` printed
   `metadata.streams[0].type`, so every media row's second line read `media`. It now
   prints the desktop library's line — `mov, mp4 · 0.512 s · 32×24 h264 · Audio aac` —
   built from the core's `metadata`, not from the file name.
6. **The inspector named a uuid where a person needs a track.** It printed
   `selectedTrackId`; it prints `V1` now, counted per kind as
   `apps/or_app/lib/support/timeline_labels.dart` counts them, and the track head
   reads `V1 · 1 clip`.

The editing verbs were then driven end to end against the same project: `undo` took
one clip to zero and `redo` brought it back; `S` at 0.35 s split a `1/4`-second clip
into `1/10` and `3/20` spanning `1/4` and `7/20`; `Delete` removed the selected clip.
Each answer moved the project's own revision (5 → 7 → 8) and arrived at the page over
the event stream, which is the point: the page has no history of its own.

The relayed picture was exercised for the first time here too: with a clip on the
timeline, `/api/preview/frame` answered a real 32×24 PNG whose pixels are the clip's
own colour (`49, 100, 151`), where an empty project had answered 200 with a blank
frame and no media had answered 503.

The refusals the surface can answer with had no sentences either, which
`crates/or_app_bridge/tests/refusal_sentences.rs` caught rather than the browser:
`WEB_INVALID_TIME` and `WEB_PREVIEW_NOT_READY` were worded for a log and answered by
no table, so the app's fallback would have printed `the denominator must be a positive
32-bit value` under the viewer. Five web codes now sit in
`apps/or_app/lib/project/project_error_message.dart`, and the panel appends only the
port the person typed to the table's bind sentence.

A fourth defect surfaced only when a lane drove the real shell instead of the panel in
isolation: `OrPanel` is a decorated box, so the row's `SwitchListTile` had no `Material`
above it and the framework asserted `ListTile background color or ink splashes may be
invisible` — the panel drew, and every journey through it threw. The switch is wrapped
in `Material(type: MaterialType.transparency)`, as every switch in `settings_screen.dart`
already was.

Two layout defects came from the same session at narrow widths: the range input's
intrinsic width kept `flex: 1` from shrinking (measured `INPUT.scrub` ending at 484 and
`OUTPUT.timecode` at 578 in a 380 px window), and a wrapping `.upper` sized a `flex: 1`
viewer to 0 px. Both are fixed in `crates/or_web/assets/app.css` with the measurement
beside the rule; the phone layout stacks rail, panel, viewer, inspector.

## What was driven end to end

A throwaway `webrun` binary (`/tmp/webrun`, outside the repo) started `WebServer` over
a real `ProjectFileSession` on `127.0.0.1:8799`. Chrome then, over CDP:

- loaded the page: `status: live`, project name and `rev 0` drawn from `/api/session`;
- received a `timeline.track.add` issued by `curl`, and the page redrew to one track row
  without a reload (`project_changed` over SSE);
- renamed the project through `window.orRemote.renameProject`, and the page's own name
  and the host's summary both changed;
- saved through `POST /api/save`: `project_revision` 1 → 2 and the Save button then
  reported `disabled: true` from the session's `dirty: false`.

Screenshots captured at 1600×1000 and 380×900; the wide capture is
`/tmp/remote-1600.png`, not committed.

## Packaging

`flutter build linux --release`, then
`scripts/stage_linux_bundle_ffmpeg.sh` and `scripts/stage_codec_licences.sh stage`, then
`scripts/package_linux_deb.sh` with `umask 022` (without it, `dpkg-deb` refuses the
`mktemp -d` control directory at mode 700:

`dpkg-deb: error: control directory has bad permissions 700 (must be >=0755 and <=0775)`).

Built from the tree at `d62e4bbf66e4` (`scripts/package_linux_deb.sh` suffixes the
version with the source SHA it is given, so the version names that build). The two
commits after it touch only documentation, so this package is the code at the
branch head; a copy is kept at
`/home/huou07/or-build/remote-web-release/opencut-reinforced_20261208-remote-web-amd64.deb`.

```
dist/opencut-reinforced_20261208-remote-web-amd64.deb   22 413 948 bytes
sha256 a096dd494c8773113f4b376c91c1985c23b549448b06c26c205d73bbd68d6cd2
Version: 0.1.32+d62e4bbf66e4
```

The package carries 69 entries, including `opt/opencut-reinforced/lib/libor_app_bridge.so`
with the web assets embedded — `strings` over that library finds
`This project has no media yet`, `--background-raised`, `WEB_BIND_FAILED`,
`timeline.clip.split` and `WEB_PREVIEW_NOT_READY` — the page, the editing verbs and
the refusal sentences the branch's later commits added. `strings` over
`lib/libapp.so` finds the Settings row's `Remote (web)` and `Serve to the network`. `dpkg-deb -x` and `ldd` over the extracted
binary resolves every shared object (`0` "not found").

## What is not verified

- No browser other than Chromium was driven; Firefox and Safari are UNVERIFIED.
- The frame relay's picture was compared only against itself: a clip of the fixture
  relayed as a 32×24 PNG of one colour, which is what that 32×24 fixture is. Pixel
  parity with the desktop viewer was not measured — the desktop window could not be
  captured on this host (see below).
- A `0.0.0.0` bind was not exercised from a second machine on a VPN; only loopback was
  driven, and `reachable_address`'s wildcard branch is covered by its unit lane.
- `.deb` installation (`dpkg -i`) was not performed; the package was unpacked and
  inspected instead.
- The **packaged release binary was run** under Xvfb (`Xvfb :89 -screen 0
  1440x900x24` + `openbox`, `LIBGL_ALWAYS_SOFTWARE=1`, `GDK_BACKEND=x11`): it starts,
  opens a 1440×900 window and stays up. Its pixels could not be captured — `scrot`,
  `import`, `xwd | convert` and `ffmpeg -f x11grab` all return a single black frame
  while a plain `xmessage` in the same Xvfb captures two colours, so the window is
  drawn through a surface the X grab does not see (the log names
  `Using the Impeller rendering backend (OpenGLESSDF)`). The Settings row inside the
  packaged build is therefore asserted by `strings` over `libapp.so`, not by a
  screenshot; the row itself is held by the widget lanes.

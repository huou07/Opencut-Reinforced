# A browser is a second view of one project

**Date:** 2026-12-08
**Host:** Debian 13, i5-13500T, UHD 770, `/dev/nvme0n1p2`
**Branch:** `feat/remote-web-ui` (from `9a33f16e`, on `main` `9d017235`)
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
| Socket integration | `cargo test -p or_web --test server` | 20 passed |
| Shared host | `cargo test -p or_ipc` | 13 + 11 + 4 passed |
| Bridge wiring | `cargo test -p or_app_bridge --test web_surface` | 8 passed |
| Settings row | `flutter test test/settings_screen_test.dart` | 6 passed |
| Whole window | `flutter test test/widget_test.dart` | 328 passed |
| Static analysis | `dart analyze lib test` | No issues found |
| Repository gate | `bash scripts/check-repo.sh` | passed (1926 tracked files) |
| Rust formatting / lints | `cargo fmt --all -- --check`, `cargo clippy -p or_web` | clean |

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

Built from the tree at `90c7ea6b4af3` (`scripts/package_linux_deb.sh` suffixes the
version with the source SHA it is given, so the version names that build):

```
dist/opencut-reinforced_20261208-remote-web-amd64.deb   22 416 536 bytes
sha256 110f2d4a408f9909e2a8d41a756308db56356604ed4b97cedaa6c92d876982b3
Version: 0.1.32+90c7ea6b4af3
```

The package carries 69 entries, including `opt/opencut-reinforced/lib/libor_app_bridge.so`
with the web assets embedded — `strings` over that library finds
`This project has no media yet`, `--background-raised` and `WEB_BIND_FAILED`, and
`strings` over `lib/libapp.so` finds the Settings row's `Remote (web)` and
`Serve to the network`. `dpkg-deb -x` into `/tmp/debcheck` and
`ldd` over the extracted binary resolves every shared object (`0` "not found").

## What is not verified

- No browser other than Chromium was driven; Firefox and Safari are UNVERIFIED.
- The frame relay's picture was not compared against the desktop viewer's pixels: the
  demo project had no media, so `/api/preview/frame` answered `503
  WEB_PREVIEW_UNAVAILABLE` throughout. The relay's own lane
  (`the_frame_relay_answers_for_a_real_project`) covers the three answers against a
  project with a preview runtime, but not visual parity.
- A `0.0.0.0` bind was not exercised from a second machine on a VPN; only loopback was
  driven, and `reachable_address`'s wildcard branch is covered by its unit lane.
- `.deb` installation (`dpkg -i`) was not performed; the package was unpacked and
  inspected instead.

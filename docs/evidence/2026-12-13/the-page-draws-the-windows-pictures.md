# The page draws the window's pictures

Scope: whether a browser can show media thumbnails and waveforms, and what it took
to make it ask. Measured on Debian against a live host (desktop bundle built from
this tree, staged web build, port 8737), not packaged acceptance.

## Why this run

The page had no media pictures at all: `RemoteProjectGateway` never implemented
`requestMediaThumbnail`/`requestMediaWaveform`/`readMediaArtifact`, so every library
row fell back to a still frame or a blank tile. Thumbnails and waveforms are the
first thing a remote editor notices missing, and they were the frontier the web
architecture page named after `close` and OTIO import were routed.

## What was built

- `crates/or_web`: a `MediaArtifactHandler` door beside `MediaImportHandler`, and two
  routes — `POST /api/media/artifact` (`{kind, media_id}` → `{state, cache_key,
  error_code, message}`) and `GET /api/media/artifact?kind=…&key=…` (the bytes, with
  `Cache-Control: public, max-age=3600`). Without a handler both answer
  `503 WEB_ARTIFACT_UNSUPPORTED`; a key the cache does not have is
  `404 WEB_ARTIFACT_NOT_FOUND`; a path is never accepted, only a cache key.
- `crates/or_app_bridge/src/api/web_surface.rs`: `SurfaceMediaArtifacts` holds the
  window's own `MediaArtifactService` and the shared host. It asks the host for the
  media item, requests the artefact, and **waits up to 30 s** for it, because the
  page's preview model reads the bytes immediately when told `ready` and its event
  stream is empty — an answer of `queued` with no events behind it would leave a grey
  tile forever.
- `apps/or_app/lib/project/remote_project_gateway.dart`: the three methods, mapping
  the host's state strings onto `ProjectMediaArtifactRequestState`, reading bytes
  through the binary transport, and treating a 404 as "not there yet" (null) rather
  than a row failure.

## The defect the first browser pass found

With the routes in place, the page still asked for nothing: the network log showed
`media.list`, `timeline.tracks`, `timeline.clips` and not one
`/api/media/artifact`. `mediaPreviewKind` decided from `item.videoDetails` /
`item.audioDetails` — the window's formatted sentences (`1920×1080 h264`) — and
`RemoteProjectGateway._mediaItem` deliberately leaves those null ("the page has the
streams but not the sentences"), so every item planned no preview at all. The model
now carries `hasVideoStream`/`hasAudioStream` (parsed from the probe's stream kinds
by the page, and from the details by the window), and `mediaPreviewKind` reads the
flags first and falls back to the sentences.

## Measured

| Check | Result |
|---|---|
| `POST /api/media/artifact` for the demo's video, against the live host | `{"cache_key":"32055f33…","state":"ready","error_code":null}` in **11 ms** (the window had already cached it) |
| `GET /api/media/artifact?kind=thumbnail&key=32055f33…` | `200`, `Content-Type: image/png`, `Cache-Control: public, max-age=3600`, **17 466 B**, `PNG image data, 320 x 180` |
| Chromium, 1920×1200, staged build | 4 artifact calls, all `200`: two requests (JSON, 129 B) and two reads (PNG, 17 466 B and 116 B); **no page errors**; screenshot `/tmp/orweb/page-thumbnails.png` |
| `cargo test -p or_web --test server` | **54 passed** (3 new: reads the cached picture, a missing key is 404, a window without a cache is 503) |
| `flutter test test/media_preview_plan_test.dart test/remote_media_page_test.dart test/remote_media_artifacts_test.dart` | **14 passed** (6 new artifact-mapping cases, the browser row's stream flags, and the preview kind a browser item now plans) |

## What this does not establish

- No pixel comparison: the browser run proves the page asked, received 200 PNG bytes
  and logged no error; it does not assert the tile's final pixels.
- The 30-second wait is a thread per request. A host whose FFmpeg is missing answers
  `CACHE_UNAVAILABLE` quickly; a slow decode on many rows serialises behind the
  library's own queue, which is the same queue the window uses.
- Waveforms share the route and the tests, but the browser run only had a video and a
  still in the library; no audio row was drawn in that session.

## Reach

The same staged build answered through the WireGuard address as well as the
loopback one: `GET http://10.8.0.1:8737/` → `200`, and `/api/app-info` returned
`{"name":"Opencut Reinforced","version":"0.1.32","license":"GPL-3.0-or-later"}`.
`ss -ltn` shows the window listening on `0.0.0.0:8737`, so the VPN address is the
host's own interface (`wg0`, 10.8.0.1/24) and no second listener exists.

## The window after the model change

`editor-journey` re-ran on this tree through `scripts/or_ui.py` after
`ProjectMediaItem` gained the stream flags (fixture `/tmp/regress-editor`,
`RESULT: OR_UI=PASS`), so the window's own library still plans and draws its
previews from the formatted details it has always read.

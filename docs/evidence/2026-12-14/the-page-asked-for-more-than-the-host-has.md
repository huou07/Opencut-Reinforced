# The page asked for more than the host has

Scope: why a browser session at `http://127.0.0.1:8737/` could select a track and
then answered "OR could not read that request. Nothing was changed", and what the
same page can do after the fix. Measured 2026-12-14 on the live host (dev bundle
from `219bd43d` with the web build staged) against the Demo project.

## The refusal, replayed outside the browser

The page's failing request, captured from Chromium:

```
POST /api/query {"query_id":"timeline.clips","schema_version":2,"arguments":{
  "track_id":"6c027007-59f6-4710-ab7d-4b4444f04608","offset":0,"limit":200}}
=> 409 {"code":"INVALID_ARGUMENTS","message":"operation arguments are invalid"}
```

The same query with the same track, replayed with `curl`:

| `limit` | Answer |
|---|---|
| 50 | 200, the clip page |
| 200 | 409 `INVALID_ARGUMENTS` |

The owner of the rule is the core: `crates/or_core/src/application/mod.rs:63-65`
declares `MAX_MEDIA_PAGE_SIZE = 100`, `MAX_TIMELINE_CLIP_PAGE_SIZE = 100` and
`MAX_TIMELINE_MARKER_PAGE_SIZE = 100`, and the `timeline.clips` readers
(`crates/or_core/src/application/queries.rs:66`, `:109`) and the media reader
(`:232`) answer `INVALID_ARGUMENTS` above the cap. The window's own timeline
already pages at 100 (`_timelineClipPageSize` in
`apps/or_app/lib/shell/app_shell.dart:97`); the page's gateway did not.

## The fix and its lane

`apps/or_app/lib/project/remote_project_gateway.dart` now carries `_hostPageLimit
= 100` with the cap's location named, pages its two internal readers
(`_clipEntry`, `_mediaFacts`) and the three paged reads (`timeline.clips`,
`media.list`, `timeline.markers`) at that cap, and clamps a caller's larger
number instead of sending it. `apps/or_app/test/remote_page_limit_test.dart`
holds this against a fake host that refuses anything above 100: reading a clip to
restate it stays under the cap, and a caller asking for 1000 is clamped.

## What the page can now do, end to end

With the fixed bundle reloaded, opening the export sheet and pressing Continue
reaches the host and completes:

```
POST /api/export/start => 200 {"succeeded":true,"message":"Export queued.",
  "job":{"id":"5e3d0891-…","state":"queued"}}
POST /api/export/status => job state "succeeded", progress 150/150,
  detail "This delivery is already this render byte for byte, so nothing was
  encoded again."
```

The job reused the existing `Demo.mp4` delivery because nothing had changed, so
no new file appeared — the export succeeded, it did not encode again. A second
pass that tried a different preset row started no job, so which rect selects
which profile is still read by guesswork; the sheet's Cancel and Continue rects
are known (`1005,851 70×32`, `1082,851 88×32`).

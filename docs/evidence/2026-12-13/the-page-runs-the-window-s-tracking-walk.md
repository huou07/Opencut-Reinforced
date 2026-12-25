# The page runs the window's tracking walk

Scope: whether stabilising or following a clip works from the page, with the
same decode walk, the same edit and the same report the window produces.
Measured on Debian against a live host (desktop bundle and staged web build from
this tree, port 8737).

## What was built

- `crates/or_web`: a `PreviewTrackingHandler` door and `GET
  /api/preview/track?track_id=…&clip_id=…&stabilise=…&stride_frames=…`, answering
  the walk's report as JSON (`503 WEB_TRACKING_UNAVAILABLE` without a handler,
  `400 WEB_INVALID_TRACKING` for a missing id or a non-boolean mode, `409` with
  the walk's own code). `WebServer::start_with_every_surface` takes every door;
  `start_with_handlers_and_transition` and the older constructors delegate.
- `crates/or_app_bridge`: `dispatch_command_host` (a command against a shared
  host, answered as the window's action result), `track_frame_rate_host`,
  `track_clip_host` — the body of `track_timeline_clip_inner` moved out, so the
  method the window calls and the handler the page calls run one walk. The write
  still travels as `timeline.clip.update`, so a tracked clip is an ordinary
  edit: it dirties the project, bumps the revision, and undo reverses it.
- `apps/or_app/lib/project/remote_project_gateway.dart`: `trackTimelineClip`
  reads the report and builds the same `ProjectClipTracking` the window builds; a
  refusal becomes a failed report with its code rather than an exception.

## Measured on the live page

| Check | Result |
|---|---|
| `GET /api/preview/track` for the demo's 5 s clip, `stabilise=true`, stride 2, before a sequence rate is set | `409 {"code":"NO_SEQUENCE_RATE","message":"This sequence has no frame rate to sample at."}` — the walk refuses by name |
| frame rate set through `POST /api/command` `timeline.sequence.set_frame_rate` (30/1) | `200`, revision 8 → 9 |
| the same track request afterwards | `200` in **249 ms**: `keyframes 64`, `measured_frames 76`, `source 1280x720`, `working_factor 2`, `gaps 0`, `steady true`, revision 9 → 10, project dirty |
| `history.undo` then `/api/save` | revision 11, clean — the tracking edit was one undoable command |
| `cargo test -p or_web --test server` | **62 passed** (4 new tracking lanes: report, refusal code, absent door, bad mode) |
| `flutter test test/remote_tracking_test.dart` | **2 passed** (the query it sends; a refusal as a report) |

## What this does not establish

- The inspector's "stabilise" button was not clicked in Chromium in this pass;
  the route, the transport mapping and the gateway's report are what is covered,
  and the window's own widget lane for the same call is unchanged.
- The numbers are this fixture's (a near-static 5 s clip); they show the walk ran
  and wrote, not how good the stabilisation looks on a shaky shot. Quality of the
  result is the tracker's own subject and was not re-measured here.

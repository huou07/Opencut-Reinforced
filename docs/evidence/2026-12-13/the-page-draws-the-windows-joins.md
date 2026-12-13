# The page draws the window's joins

Scope: whether the page's transition picker can show "how does MY cut arrive",
drawn over the clip's own footage by the window's renderer. Measured on Debian
against a live host (desktop bundle built from this tree, staged web build, port
8737), not packaged acceptance.

## What was built

- `crates/or_web`: a `PreviewTransitionHandler` door and `GET
  /api/preview/transition` (`track_id`, `clip_id`, `kind`, `progress_basis_points`,
  `width`, `height` → `image/png`; `503 WEB_TRANSITION_UNAVAILABLE` without a
  handler; `400 WEB_INVALID_TRANSITION` for a missing parameter; `409` with the
  renderer's own code). `WebServer::start_with_handlers_and_transition` is the new
  constructor; the old one delegates with `None`, so every existing caller and
  lane is unchanged.
- `crates/or_app_bridge`: the window's resolution, decode and render steps became
  free functions over `SharedProjectHost` (`query_host`, `media_item_host`,
  `find_timeline_clip_state_host`, `find_visual_clip_host`, `track_target_host`,
  `clip_picture_source_host`, `clip_frame_host`, `transition_frame_host`,
  `transition_view_host`), and the two `ProjectHostHandle` methods delegate to
  them. `SurfaceTransitionPreview` carries the shared session and calls that one
  path, so the window and the page cannot disagree about a join.
- `apps/or_app/lib/project/remote_project_gateway.dart`:
  `previewClipTransition` reads the PNG over the binary transport and answers
  `null` on a refusal, which is what the window's picker already falls back from.

## Measured

| Check | Result |
|---|---|
| `GET /api/preview/transition` with `kind=cross_dissolve`, 320×180, progress 5 000, against the live host | `200`, `image/png`, **24 593 B**, **33 ms**, `PNG image data, 320 x 180, 8-bit/color RGBA, non-interlaced` |
| `kind=whip_pan` | `200`, 28 411 B, 51 ms |
| `kind=light_leak` | `200`, 48 433 B, 50 ms |
| a name that is not a transition (`dissolve`) | `409 {"code":"TRANSITION_NOT_FOUND","message":"no transition is named dissolve"}` — the honest refusal, not a reference swatch |
| `cargo test -p or_web --test server` | **58 passed** (4 new: frame, refusal, absent door, missing argument) |
| `cargo test -p or_app_bridge --lib preview` | **162 passed** after the extraction |
| `flutter test test/remote_transition_preview_test.dart` | **2 passed** (the query the page sends; a refusal is no picture) |

## What this does not establish

- The page's own picker was not driven in Chromium in this pass: the semantics
  tree of the staged build aggregates to seven nodes and cannot reach the
  inspector's dropdown. The route, the transport mapping and the picker's
  existing widget lanes are what is covered; a browser drive of the dialog is the
  next measurement rather than a claim of this one.
- The reference swatch a text clip falls back to on the window is still an
  in-process render (`rust.previewTransition`); a page drawing a join on a title
  therefore shows no swatch rather than a reference picture. That is a deliberate
  gap of this route, not a refusal invented at the picker.

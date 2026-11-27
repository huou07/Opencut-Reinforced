# A view nothing wrote

`Last reviewed: 2026-11-27`

The runtime session model has carried a per-tab timeline view since it was
written. `TabViewState` (`crates/or_core/src/workspace_session.rs:78` and `:81`)
holds `scroll_pixels` and `zoom_per_mille`; the bridge exposes both
(`crates/or_app_bridge/src/api/workspace_session.rs:27`, `:189`); the reader
validates them; and the matrix row for the multi-project workspace says
"per-tab playhead/selection/scroll/zoom" as though the whole set were live.

No Dart code ever produced either number. The panel kept its zoom in a private
`_timelineZoom` and its scroll in a `ScrollController`, and nothing outside the
panel could read either one. So `rememberedFrom` wrote `scrollPixels: 0,
zoomPerMille: 0` on every save, and a restored tab opened at the default zoom on
the left edge — while the playhead beside it came back correctly.

This is the third defect of one shape in three rounds: a field, a serialiser, a
bridge and a reader that all exist, and no writer. The playhead was the second
(see `a-playhead-nothing-wrote.md`); the strip gestures were the first (see
`a-strip-that-forgot-its-arrangement.md`).

## Why a save-time poll would not have worked

The obvious repair — read the two numbers inside `_rememberSession()` — is what
the playhead needed and it is not enough here. A scroll notifies its controller
on every frame of a drag, and a zoom is a discrete event; the shell sees neither.
Polling at save time would also write a stale pair: the row is saved when
something ELSE happens (a tab closes, a summary arrives), so the numbers would be
whatever the panel held at that unrelated moment.

So the panel reports. It calls `widget.onViewChanged(zoom, scrollPixels)` from a
scroll listener and from `_changeTimelineZoom`, and the shell debounces the save.

## What ships

`apps/or_app/lib/screens/editor_timeline_panel.dart`:

- `double get timelineScrollPixels` — the controller's offset, or 0 before it has
  clients.
- `void Function(double zoom, double scrollPixels)? onViewChanged`.
- `_reportTimelineView()` — de-duplicated against `_reportedZoom`/`_reportedPixels`
  so a notification that changed nothing does not write the file. A scroll
  controller notifies on every frame of a drag AND again on every layout; without
  the de-duplication a static window would rewrite the row on every relayout.
- `restoreView({zoom, scrollPixels})` — clamps the zoom to 0.125..8, clears
  `_fitTimelineToView`, and then **waits for the scroller**, retrying for up to
  `_restoreFrameAttempts = 120` frames.

`apps/or_app/lib/shell/app_shell.dart`:

- `_onTimelineViewChanged` cancels and re-arms a 400 ms `_viewRemembered` timer,
  which calls `_rememberSession()`. The timer is cancelled in `dispose()`, the
  same rule the save notice learned (`the-timer-that-outlived-the-window.md`).
- `_applyRememberedTimelineView(RememberedView?)` applies the remembered pair and
  retries for up to `_rememberedViewAttempts = 120` frames while the editor pane
  does not yet exist.

`apps/or_app/lib/shell/session_restore.dart`: `rememberedFrom` takes a `viewFor`
callback and writes `scrollPixels: view.scrollPixels.round()`,
`zoomPerMille: (view.zoom * 1000).round()`.

## Two defects this increment found in itself

**The restore was nested under the playhead.** `_applyRememberedView` returns
early when a tab has no remembered playhead, and the view application had been
written INSIDE that function after the seek. A row carrying a zoom and no playhead
therefore restored nothing. Split into `_applyRememberedTimelineView` and called
before the playhead is considered.

**One post-frame callback silently dropped the scroll.** The first version jumped
in a single `addPostFrameCallback`, which runs while the project is still opening:
`_horizontalController.hasClients` was false, so the callback returned and the zoom
— applied through `setState` and therefore on the next frame regardless — landed
alone. Measured in the lane as `zoom=2.0 scroll=0.0 exts=0.0,12.4`: the panel was
at the right zoom and the left edge. A half-restore is worse than none, because it
looks like the feature works. `_applyPendingView` now re-arms itself until a scroll
position exists.

## The lanes, and what makes each one red

| lane | asserts | mutant that makes it red |
|---|---|---|
| `a remembered tab carries the zoom and scroll of its timeline` | two zoom steps leave the row above a fit | `_reportTimelineView` returns early → `Expected: a value greater than <1000> / Actual: <0>` |
| `a remembered frame lands at the zoom and scroll it recorded` | a row with `zoomPerMille: 2000` puts the panel at 2× | no restore at all → `Expected: a numeric value within <0.001> of <2.0> / Actual: <1.0>` |
| `a timeline takes a scroll it is told to restore` | a restored offset reaches the scroller | `if (offset > 0 && false)` → `Expected: a value greater than <0> / Actual: <0.0>` |

The third lane is deliberately separate from the second: a restored fixture in
this shell draws an empty track list, so `maxScrollExtent` is 0 and a positive
offset could only be asserted against a timeline that has a canvas. Splitting the
row half from the panel half keeps each lane proving one thing — the first draft
asserted `greaterThan(0)` in the restore lane and failed for a reason that had
nothing to do with the fix.

## What this is NOT

- The zoom is clamped to 0.125..8 on the way in, so a row written by a future
  build with a wider zoom opens at the nearest supported value rather than at a
  zoom this build cannot draw.
- The scroll is clamped to `maxScrollExtent`, so a project that got shorter while
  the window was closed opens at the end of its content rather than past it.
- Only the tab in front has a live panel, so only its view is written on a change;
  the other tabs keep whatever they recorded when they were last in front. That is
  the same rule the playhead follows, for the same reason: asking an unmounted
  panel would be inventing a number.
- Nothing here proves the two numbers survive a machine restart on real hardware;
  the lanes use the `SessionStore` seam. The disk format is the one
  `a-playhead-nothing-wrote.md` already exercises.

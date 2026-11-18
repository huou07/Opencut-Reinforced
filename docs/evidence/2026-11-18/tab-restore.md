# A tab row that survives the window closing, and the save that would erase it

Revision: after `c822b3f1`, macOS (Apple M5), 2026-11-18.

## What was missing

The shell grew a tab strip before this slice and the Rust session model
(`or_core::WorkspaceSession`) landed with it — a format, a schema number, thirteen
lanes, and four enforced rules. Nothing ever called it. `_tabs` lived in the
`State` and died with it, so closing the app lost the row of open projects even
though the model describing that row was complete and tested.

The gap was not the model. It was a bridge and a caller.

## The bridge

`crates/or_app_bridge/src/api/workspace_session.rs` exposes the model rather than
re-describing it:

- `load_workspace_session(path) -> RememberedSession` and
  `save_workspace_session(path, tabs, active_project_id)`.
- `RememberedTab { project_id, path, playhead, selected_clip_id, selected_track_id,
  scroll_pixels, zoom_per_mille }`, with the playhead as `numerator/denominator`
  text so an exact fraction survives a JSON round trip.
- The save path **rebuilds the model through its own methods** (`open`, `set_view`,
  `activate`) instead of writing JSON. `open` is what refuses a project twice in one
  window; a second writer skipping it would emit a file the model then refuses to
  read, which is the shape of bug that only appears after a relaunch.
- A stale active id is activated rather than treated as an error, so a row whose
  front tab is gone loses that one fact instead of the whole session.

Seven lanes, proven red by dropping the view write: `a_playhead_survives_as_a_fraction`
failed with the playhead missing from the round trip.

## The shell

`apps/or_app/lib/shell/session_restore.dart` is the Dart side: `RememberedTab`,
`RememberedSession`, a `SessionStore` interface, `PersistentSessionStore` (through the
Rust model) and `MemorySessionStore` for lanes. The file is `tabs.json` in the app
support directory — deliberately not `session.json`, which the Rust CLI uses for
something else.

`AppShell` gained `sessionStore`, `_projectIdsByPath`, `_restoreSession()` at launch
and `_rememberSession()` after a project's summary arrives or a tab closes.

**The id, not the path.** A tab is keyed by its path until a summary names the
project, and the session file records a project id because a project can be moved or
copied. `rememberedFrom` therefore takes a `projectIdFor` callback and SKIPS a path
with no known id rather than guessing: a restored tab whose id was a path would fail
on the following launch, and a restore that half-works is worse than one that opens
fewer tabs. Proven red by making the shell store the path —
`a remembered tab must name its project, not its file`.

**Restore is automatic**, which reverses an earlier instinct to make it a prompt.
The tab strip promised persistence when it was drawn; a row that exists only in
memory is a row nobody can rely on. Reopening is also the safe direction: the file is
re-read from disk rather than reconstructed from a remembered copy, so a project that
changed while the window was closed comes back as it is now.

## The race, which is the interesting part

Two flags, not one:

```dart
bool _sessionRestoreAttempted = false;  // the restore has STARTED
bool _sessionRestored = false;          // the restore has FINISHED
```

Attempting and completing are different moments. A restore still reading the file
leaves the tab row empty, and a save in that window writes the EMPTY row over the one
being read — a relaunch losing a workspace nobody closed a tab in. The lane holds the
store's `load` on a `Completer`, opens a project while it is held, and asserts
`store.saves == 0`; dropping the `if (!_sessionRestored) return;` guard fails it with
`a save made before the restore finished must not overwrite the row`.

A first attempt at this lane held the gate and asserted an open call count instead,
and passed with the guard deleted — the assertion was about the wrong thing. The
current one asserts exactly the write the guard prevents.

## Lanes

| File | What it holds |
|---|---|
| `crates/or_app_bridge/src/api/workspace_session.rs` | round trip; playhead as a fraction; an untouched tab stores no view; a missing file is empty; a broken file is reported; a malformed playhead is refused; a stale active id loses no tabs |
| `apps/or_app/test/session_restore_test.dart` | every tab with a known id is remembered in order; a tab with no id is skipped; the active tab is remembered by project id; a playhead survives exactly and is unreadable-not-fatal when malformed; the memory store round trip |
| `apps/or_app/test/widget_test.dart` | an open project is remembered by project id; a save before the restore lands cannot erase the remembered row |

## What this does not do

- **The scroll and the selection are still not re-applied.** The playhead IS, through
  the same pending-seek channel an illustration insert uses. The selection is
  deliberately not: a selection is a statement about what the person is working on, and
  reopening a file days later with a clip still selected invites an edit against
  something they have forgotten was chosen. The scroll is a layout detail that would
  have to be applied by the timeline rather than the viewer.
- **No tab groups.** The workspace manifest carries groups; the strip does not draw
  them.
- **No cross-window restore.** Two windows still share one `tabs.json`, which is why
  the file is machine-local rather than part of a workspace manifest — a second window
  will overwrite the first one's row on exit.

## The place inside the tab

The row coming back is half the promise; the place inside it is the other half. The
playhead is re-applied through a channel that already existed: `_pendingPreviewSeek`
plus `_pendingPreviewSeekInstance`, the pair an illustration insert uses to move the
viewer to what it just added. Renamed from `_pendingMotionPreviewPosition` in this
slice, because two things now ask for the same thing and a field named after one of
them would have been a lie the second caller had to live with.

Three rules:

- **Only for the instance it was made for.** The seek names a project instance; opening
  a different project between the request and the render would otherwise move the wrong
  playhead.
- **Never past the end.** A project that got shorter while the window was closed would
  otherwise ask the viewer to seek outside itself, so the content end is asked for
  first. A preview that cannot answer costs the restore its playhead and nothing else.
- **Never to zero.** A remembered playhead at the start is the same as not moving, so
  it is skipped rather than performed.

**The lane had to be rewritten once.** Its first draft asserted that the editor was on
screen after a restore, which stayed green with the seek deleted — it was testing that
a project opened, not that the place came back. It now asserts what the gateway was
asked for (`previewSeekCalls`, `lastPreviewSeek.canonical == '7/3'`), and deleting the
seek fails it with `Expected: '7/3'  Actual: '0/1'` — the fresh open's own position.

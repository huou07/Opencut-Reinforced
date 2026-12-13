# The page edits, undoes and redoes through the host's own commands

Date: 2026-12-14. Host: the development bundle serving `http://127.0.0.1:8737/`;
driven by Playwright Chromium at 1920×1200, with Flutter's semantics tree enabled
by clicking `flt-semantics-placeholder`.

The page's own controls reach the same `ApplicationRequest`s the window sends, and
the host's revision is the witness. All three verbs were measured on the open Demo
project during one session (revision shown is the host's, read through
`GET /api/session`):

| Step | Revision | Clips in V1 | What happened |
|---|---|---|---|
| start | 21 | 1 | Demo open, saved |
| blade cut: press `c`, click the video clip at the 3 s playhead | 22 | 2 | the cut landed on the project, so the timeline really split |
| `Control+z` | 23 | 1 | the cut was undone; the undo itself is a history command, so the revision steps forward |
| `Control+Shift+z` | 24 | 2 | the undone cut came back |
| `history.undo` (once more, to leave the door as it was found) | 25 | 1 | content equals the saved project, and the host reports `dirty: false` |

The same run also proved the keyboard reaches the page in general: with
`FLUTTER-VIEW` focused, `ArrowLeft` moved the preview position `5 → 4 → 3`, and
`Control+z`/`Control+Shift+z` fired the shared `UndoProjectIntent`/
`RedoProjectIntent` bindings (`apps/or_app/lib/shell/app_shell.dart:257-258`).
The blade tool's aria label on the page says `Blade tool (C) · click a clip to cut
it`, which is the path that cut the clip here.

### The split chords, after a run that read as a failure

An earlier run pressed `s` and `Control+b` after clicking the clip and saw the
revision unchanged, which looked like a page defect. It was not: the playhead sat
at 0 s (the clip started at 0) in one run and at the clip's end in another, and
`splitSelectedClipAtPlayhead` deliberately returns when
`position <= clip.timelineStart || position >= clip.timelineEnd`
(`apps/or_app/lib/screens/editor_timeline_panel.dart:2139-2141`). A cut at a
boundary makes no clip shorter, so it is a no-op rather than an error.

With the playhead inside the clip the chords do fire, measured in one run on Demo:

| Step | Revision | Clips in V1 |
|---|---|---|
| start (one clip) | 26 | 1 |
| `s` after clicking the clip | 27 | 2 |
| `Control+z` | 28 | 1 |
| `Control+b` after clicking the clip | 29 | 2 |
| `Control+z` | 30 | 1 |
| `history.undo` (the earlier run's cut) | 31 | 1, and `dirty: false` |

The lesson for a future probe: a keyboard verb that "does nothing" needs the
precondition it documents (here a playhead strictly inside a selected clip) before
it is called broken; the shared code states its own no-op conditions.

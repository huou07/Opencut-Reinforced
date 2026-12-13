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

What did **not** fire: pressing `s` (or `Control+b`) after selecting the clip with
a click left the revision at 25. Those bindings exist
(`apps/or_app/lib/shell/app_shell.dart:287-288`, `SingleActivator keyS` and
`OrCommandActivator keyB`), so either the selection is not what `SplitClipIntent`
reads, or the shortcut needs the timeline's own focus. This is the page's next
keyboard question; the blade route is verified and the chords are not claimed.

# The shell stopped holding one project

The multi-project row said "the GUI half is missing", and the shape of that gap
was specific: `ProjectSessionHandle? _activeSession` in
`apps/or_app/lib/shell/app_shell.dart`, referenced **115 times**. One field, one
project. Opening a second file replaced the first and offered to discard it first,
because there was nowhere for the first to go.

## What was added

| file | what it is |
|---|---|
| `apps/or_app/lib/shell/project_tabs.dart` | `ProjectTab` and `ProjectTabs` — an immutable model with the rules |
| `apps/or_app/lib/shell/project_tab_strip.dart` | the strip: a view that reports intents and owns no state |
| `apps/or_app/test/project_tabs_test.dart` | 10 lanes over the rules |
| `apps/or_app/test/project_tab_strip_test.dart` | 5 widget lanes over the strip |

`_activeSession` **stays**, and that is the design decision worth recording. It is
now the editor's handle for the tab in front, always mirroring the active tab, so
the 115 places that read it keep working. Converting every one of them to
`_tabs.active!.session` in the same round would have been a 115-site refactor whose
compiler would not catch the ones that meant "the session I started this operation
with" — the exact class of bug that makes a multi-project refactor fail late.

## The rules, and why each one exists

| rule | what it prevents |
|---|---|
| a project is never open in two tabs, by id **or** by path | two tabs on one file each hold a session and the second save discards the first tab's work |
| closing the active tab activates its right neighbour, or its left when it was last | a window with no tab in front and no error |
| a drag does not change which tab is in front | reordering is spatial, focus is not |
| `unsaved` answers for all tabs at once | "is anything unsaved" must be one question, or a quit prompt fires for the wrong tab |

The id/path pair is the same rule the Rust `WorkspaceSession` enforces, and it is
enforced in both places on purpose: the shell must not be able to construct a state
the core would refuse.

## Opening a project no longer closes one

`_openProjectLocation` used to call `_leaveCurrentProject`, which offered **Save /
Discard / Cancel** before opening the next file. That is single-document behaviour.
It now opens the file as another tab and leaves the current project exactly as it
was — same session, same playhead, same unsaved edits.

Confirmed by rewriting the journey lane, which previously pinned the old behaviour:

```
Expected: exactly one matching candidate
  Actual: Found 0 widgets with text containing Discard closes the project
```

The lane is now `opening another project adds a tab and leaves the current one
dirty`, and it asserts the opposite three ways: no discard prompt, `gateway.openCalls
== 1` with `gateway.closeCalls == 0`, and both projects present in the strip.

## Two defects the integration exposed

1. **The event streams were never re-pointed.** `_startProject` created a
   `watch(session)` subscription and the shell holds exactly one of each stream, so
   switching tabs would have left the *previous* project's events feeding this one's
   timeline. Fixed with a single `_subscribeTo(session)` that cancels both streams
   first, used by both start and switch. Every handler already guards on
   `identical(session, _activeSession)`; without the cancel those guards would have
   silently dropped the new project's events instead of corrupting them, which is
   the quieter of the two failures.
2. **A drag would have moved a tab one place too far.** `ReorderableListView.onReorder`
   reports the destination index *before* the removal, so the old code adjusted it by
   hand. Flutter deprecated that callback in favour of `onReorderItem`, which adjusts
   it already — doing both shifts a dragged tab one place left. The widget now uses
   `onReorderItem` and the lane asserts the exact destination index (`1` for the first
   tab dragged past the second), proven red by re-adding the shift:
   `Expected: <1>, Actual: <0>`.

## What this is not

- **No restore-on-launch in the shell.** `WorkspaceSession` (Rust) can persist tabs,
  and `session.json` exists, but the Flutter shell does not call it yet, so quitting
  and reopening loses the tab list. The model and the file format are ready; the
  call site is not written.
- **No tab groups.** Groups exist in the workspace manifest (`WorkspaceGroup`) and
  are not surfaced as visual groups in the strip.
- **Background tabs are not re-summarised.** A tab that is not in front keeps the
  name and dirty flag it had when it was last active. Closing one asks about its
  dirty flag and saves through the gateway, which is correct, but the flag is as old
  as the last summary.
- **No per-tab preview.** Switching tabs reloads the summary and clears the timeline
  and media caches rather than keeping a warm cache per tab; two heavy projects will
  therefore re-fetch on every switch. That is a correctness-first choice, and the
  cost is not yet measured.

Gates: `flutter analyze --no-pub` clean; `flutter test --no-pub` **709 passed**
(15 new); `cargo` gates unaffected by this round's Dart-only change.

## The bug the Windows host found in the tab title

`ProjectTab.title` split the path on `Platform.pathSeparator`. That is correct on
the host that wrote it and wrong everywhere else: a path can arrive with **either**
separator — the Rust session file stores what the picker gave it, and a project
copied between hosts keeps its own shape. On Windows a `/`-separated path was never
split at all, so a tab whose project had no name yet showed the *whole path* as its
label.

`flutter test` on macOS passed; the Windows run failed on
`a tab with no name falls back to its file name` alone. The fix splits on a
character class (`[/\\]`), needs no `dart:io` import, and the lane now covers three
shapes: a POSIX path, a Windows path, and a bare file name with no separator at all.
Proven red by narrowing the class back to `\\` only:
`Expected: 'some episode.orproj', Actual: '/projects/some episode.orproj'`.

This is the third defect in this mission that only a non-macOS host could see, and
the second that was a path-separator assumption.

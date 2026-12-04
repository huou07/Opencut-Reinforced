# The timer that outlived the window

Date: 2026-11-26
Host: Debian 13, `apps/or_app` at `9207d62f` + this increment.

## The defect

A save that outlasts 200 ms says "Saving…" in the application bar, which the
previous increment added so that an eight-second outlast does not read as a hang:

```dart
void _announceSlowSave() {
  _saveNotice?.cancel();
  _saveNotice = Timer(_saveNoticeDelay, () {
    if (!mounted) return;
    setState(() => _saveStatus = 'Saving…');
  });
}
```

`dispose()` cancelled `_welcomeDeadline` and stopped the autosave, and did not
cancel `_saveNotice`. The callback's own `mounted` guard stops it touching a dead
State, so nothing in a running app reports this; what stays behind is a pending
timer holding a closure that outlives the shell.

## The lane, and the fact that it failed first

```
testWidgets('a pending save notice does not outlive the shell', (tester) async {
  gateway.nextSaveCompleter = Completer<void>();   // a save that never finishes
  ...Ctrl+S...
  await tester.pumpWidget(const SizedBox.shrink());  // tear the shell down
```

Before the fix the test binding reported exactly what a leak looks like:

```
A Timer is still pending even after the widget tree was disposed.
00:01 +0 -1: Some tests failed.
```

After adding two lines to `dispose` it passes. An earlier draft of the lane
pumped 400 ms and then asserted `takeException() == null`, which passed **before**
the fix as well — the binding only reports the pending timer when the test ends
without advancing the clock past it, and the `mounted` guard swallows the
`setState`. The lane that ships is the one that failed.

## Why this is worth a page

It is small, and it is the second defect in two increments found by asking "what
else does this shape" — the first being the export publish that never outlasted a
lock. Both are places where a rule was implemented in ONE of the two places that
needed it. The audit that followed this one covered every `Timer(` in the app:

| file | timers | cancelled on dispose |
|---|---|---|
| `apps/or_app/lib/shell/app_shell.dart` | 2 | `_welcomeDeadline` yes, `_saveNotice` **was not** |
| `apps/or_app/lib/screens/editor_viewer_panel.dart` | 2 | both yes |
| `apps/or_app/lib/screens/effect_browser_panel.dart` | 1 | yes |
| `apps/or_app/lib/motion/motion_library_controller.dart` | 2 | both yes |

## What this does NOT establish

- It does not prove the closure would have done harm: `mounted` is checked, so
  the visible symptom would have been the pending timer itself.
- It is a widget-test finding; the app did not visibly misbehave in use.
- It says nothing about `Future.delayed`, which has no cancellation and would
  need a `_disposed` flag if one existed here; none does.

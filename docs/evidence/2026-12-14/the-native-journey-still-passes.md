# The native journey still passes after the easing work

Date: 2026-12-14. Host: the Debian development host. Commit: `d17ada6c`.

The bounded native journey (`scripts/run_linux_ui_preflight.py`) built the Linux
debug bundle from a clean tree and ran `integration_test/linux_editor_preflight_test.dart`
under Xvfb. It drives the real Rust state through semantic actions: import or
seed a project, place a clip, move the playhead, split, undo, select and change a
clip, and check the inspector against the host's answer.

```
$ export PATH="$HOME/or-build/flutter/bin:$HOME/.cargo/bin:$PATH"
$ export FLUTTER_ROOT="$HOME/or-build/flutter"
$ python3 scripts/run_linux_ui_preflight.py
Building Linux application…
✓ Built build/linux/x64/debug/bundle/or_app
00:00 +0: Linux editor preflight uses real Rust state and semantic actions
All tests passed!       (8 s)
```

Why it matters: the same week's changes touched the animation wire (a seventh
easing), the CLI's workspace verbs and the web bundle's stage script, none of
which the widget lane covers end to end. This run is the native editor executing
those paths against `or_core` rather than against fakes.

Limits: it is one journey on one host, it is debug-mode, and it says nothing
about export, the page, or the VPN address. The page has its own receipts
(`a-browser-that-edits.md`, `the-page-can-cut-and-undo.md`,
`page-edits-undo-and-redo.md`) and export its own (`the-page-exports-a-real-movie.md`).

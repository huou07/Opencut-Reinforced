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

## The whole local gate on the same tree

Same day, on a clean tree at commit `310f3db1`, `scripts/acceptance.sh` returned
`PROJECT_ACCEPTANCE=PASS with 7 UNVERIFIED lane(s)` (`/tmp/acc4.log`): Rust core,
bridge/IPC/runtime, the three FFmpeg media lanes, the media crate, the export writer,
the performance budget, Dart format and analysis, the full Flutter widget suite at
`--concurrency=8` (1 538 passing), the bounded Linux UI preflight above, and the
secret scan all PASS; Android, macOS, Windows, packaged acceptance, platform
verification, release-gate and packaging remain hosted-CI authority and are the
seven UNVERIFIED lanes.

The two red runs before it were the mount-drift lane catching the double tap's new
callback on the trim-handle mount (`310f3db1` fixes the record, the call itself is
right: a double tap on a trim edge must never open a clip).

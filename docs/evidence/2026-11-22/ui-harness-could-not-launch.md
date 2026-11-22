# Every journey claim rested on a harness that could not start the app

*2026-11-22. `scripts/or_ui.py run <scenario>` failed with
`Failed to foreground app; open returned 1` on a freshly built debug app — a
sentence about the window server that had nothing to do with the window server.*

## What happened

The acceptance bar for this product is "a beginner can install OR and complete both
journeys through real pointer and keyboard interaction", and `scripts/or_ui.py` is
the instrument that observes it: it drives the real app through semantic selectors
and writes a transcript per step. Every GUI journey claim in this repository is a
transcript that harness produced.

On this host it had stopped working. The reported failure was:

```
Failed to foreground app; open returned 1
```

which `run_macos` already treats as a known tooling artefact — it retries once with
a clean artifact directory — so the harness reported `OR_UI=FAIL` with the retry
exhausted. Running the same command by hand with the environment visible gave the
real reason, one layer down:

```
Invalid argument(s): Failed to load dynamic library
  'or_app_bridge.framework/or_app_bridge':
dlopen(or_app_bridge.framework/or_app_bridge, 0x0001):
  Library not loaded: @rpath/libavutil.60.dylib
```

`RustLib.init()` runs in `setUpAll`, so the app process died before the first
scenario step and the only surviving message was the foreground failure.

## Why it was broken, and why nobody had to notice

`or_app_bridge` links FFmpeg by `@rpath/libavutil.60.dylib` and the debug bundle
stages no libraries. Two facts hid that:

1. `scripts/package_local_macos_app.sh` copies every `libav*.dylib` into
   `Contents/Frameworks`, but it packages the **release** bundle. A developer who
   ships a build never sees the problem.
2. `open` does not pass the caller's environment to the app, so
   `DYLD_FALLBACK_LIBRARY_PATH` — the answer for `cargo test` on this host —
   cannot help a launched bundle.

Whoever last ran a debug build had probably copied the dylibs in by hand at some
point; a clean `flutter build macos --debug` (which `flutter test -d macos` performs)
produces a bundle without them, and the harness then reports a window-server error.
The instruction "run the affected scenario with `scripts/or_ui.py`" in
`docs/reference/testing.md` therefore pointed at a command that could not succeed on
a fresh checkout of this machine.

## The fix

`scripts/or_ui.py` gained `stage_macos_ffmpeg()`, called from `run_macos` before the
test run: it copies the cached prefix's `lib*.dylib` into the debug bundle's
`Contents/Frameworks`, and the run log starts with
`staged 12 FFmpeg dylibs into the debug bundle` so the staging is visible rather
than assumed. Copying beside the framework needs no rpath edit — `@rpath` resolves
against the framework's own directory — and it is the same placement the release
packager uses, so the debug and release bundles now fail and succeed for the same
reasons.

## Proven red

With `stage_macos_ffmpeg()` returning early, the same command fails:

```
RESULT: OR_UI=FAIL (export-ready)
… Failing tests: … or_ui_scenario_test.dart: (setUpAll)
  Failed to foreground app; open returned 1
```

and with the staging in place, on a bundle whose FFmpeg libraries had been deleted:

```
 15 wait_label   ok             0.4 ms  {"label_regex":"Saved"}
 16 tree         ok           699.0 ms
RESULT: OR_UI=PASS
```

`workspace-chrome` — the scenario that exercises the tab strip and the whole
window's chrome — also passes afterwards (`RESULT: OR_UI=PASS`).

## What this says about the retry that was already there

The retry for `Failed to foreground app` is correct for a real window-server refusal
and it masked this defect for as long as it existed: the second attempt cannot
succeed when the app is missing a library. The retry stays — a host that refuses to
foreground a freshly built app is a real thing on macOS — but the reason now reaches
the log, because the failure text the retry sees is no longer the only evidence.

## What this is not

- Not a change to the release bundle. `scripts/package_local_macos_app.sh` already
  staged these libraries; this makes the DEBUG bundle behave the same way.
- Not a fix for a code defect. Nothing in `or_app_bridge` or `or_render` changed.
- Not proof that every journey passes. Two scenarios were run here
  (`export-ready`, `workspace-chrome`); the rest of `scripts/ui_scenarios/` is
  unverified at this revision, and the harness's own retry budget means a scenario
  can pass on its second attempt — the transcript, not the exit code, is the
  evidence.

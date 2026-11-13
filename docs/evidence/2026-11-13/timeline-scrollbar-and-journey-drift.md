# 2026-11-13 — a timeline bar that could not paint, and a journey that stopped reaching its fields

Last reviewed: 2026-11-13

Scope: the local macOS host (Apple M5, macOS 27.2), the real 13.orproj with its
94 media files, and the real app driven through `scripts/or_ui.py`. Both items
below were found by using the product after the gates were already green, which
is the only way either would have surfaced: neither a `cargo test` nor a
`flutter test` was red, and `flutter analyze` was clean.

## Defect 1 — the timeline's vertical scroll bar asserted on every clip click

**What a person saw.** On a project with more tracks than fit the timeline
region, the vertical scroll bar never drew a thumb, and a debug build reported a
framework exception on the first scroll notification. Selecting a clip is enough
to produce that notification, so the real project's five-track, 288-clip timeline
raised three exceptions per tap:

```
EXCEPTION CAUGHT BY ANIMATION LIBRARY
The Scrollbar's ScrollController has no ScrollPosition attached.
A Scrollbar cannot be painted without a ScrollPosition.
```

**Reproduction.** A journey opened `13.orproj`, waited for `288 clips`, then
tapped the first timeline clip. Step 5 failed with "Multiple exceptions (3) were
detected during the running of the current test, and at least one was
unexpected", and the run log carried the assertion above with the stack pointing
at `RawScrollbarState._validateInteractions` and `RawScrollbarState._handleScrollNotification`.

**Root cause.** `apps/or_app/lib/screens/editor_timeline_panel.dart` wrapped the
vertical `SingleChildScrollView` in a `Scrollbar` with no `controller`:

```dart
Expanded(
  child: Scrollbar(
    child: SingleChildScrollView(
```

A controllerless `Scrollbar` takes the `PrimaryScrollController` on desktop
platforms. The timeline's vertical view is not the primary scroll view, so that
controller has no attached position: `_debugCheckHasValidScrollPosition` fires on
every notification, and `_handleScrollNotification` starts a fade-in animation
whose status listener asserts again. The horizontal bar beside it already passed
`controller: _horizontalController`, which is why only the vertical axis was
broken.

**Fix.** `EditorTimelinePanelState` gained a `_verticalController`, the vertical
`Scrollbar` and its `SingleChildScrollView` both use it, and `dispose` releases
it. Verified on the real app: the same journey's clip tap now completes with no
framework exception, and the bar paints.

**Regression test.** `apps/or_app/test/widget_test.dart`, "a clip click paints
the timeline bar instead of asserting": mounts a workspace with a clip, taps it,
and asserts the first `Scrollbar` has a non-null controller that `hasClients`,
plus `tester.takeException()` is null. **Proven red** by stashing only
`apps/or_app/lib/screens/editor_timeline_panel.dart` and re-running the test
(`0 passed, 1 failed`); green with the fix.

## Defect 2 — `video-clip-audio` could no longer reach the sound fields

**What happened.** The journey scrolled the inspector by two fixed 1200 px steps
and then expected `inspector-audio-gain_db`. It timed out. The field was not
missing from the product: the inspector had grown since the journey was written
(the clip animation panel now sits between the picture section and the sound
section), so two steps no longer arrive at the audio rows, and a `ListView`
builds rows lazily — an `expect` cannot find a row that was never built.

**Why it was invisible until now.** The scenario was excluded from an earlier
sweep by name (`video-clip-audio`), so its staleness survived several green
sweeps. It was written when the inspector was short and has been unrun since.

**Fix.** Replaced the fixed scrolls with the harness's `scroll_until` op, which
drags the named scroll view until the target exists and then reveals it; the
journey dropped from 54 steps to 35 because the extra blind scrolls went with it.
Verified on the real app: `RESULT: OR_UI=PASS`, 35 steps, the noise field reads
`0`, the 12 dB preset writes `12`, and one `cmd+z` returns it to `0`.

This is tooling, not product behaviour, and it is recorded because the mission
treats a committed journey as runnable evidence: a journey that cannot pass is a
false claim whether or not the app is at fault.

## What this page does not claim

- The scroll-bar fix was verified by a widget test on macOS only. The defect is
  platform-neutral (it is Flutter's desktop `Scrollbar` contract, not a macOS
  quirk), and the journey that found it is not committed as a scenario, so no
  per-host rerun exists for that one change.
- The bar's appearance was not compared against a design reference; the claim is
  only that it now has a position to draw from.

## The repaired journey on all three hosts

`video-clip-audio` is committed, so it was re-run where the inspector layout is a
different size:

| Host | How | Result |
|---|---|---|
| macOS M5 | `python3 scripts/or_ui.py --report-dir … run …` | **PASS**, 35 steps |
| Debian i5-13500T | headless Weston on the real GPU, `--target linux` | **PASS**, 35 steps |
| Windows Core 5 120U | `schtasks /run /tn OrVca` in the interactive desktop session | **PASS**, 35 steps, `RESULT: exit=0` |

The scroll-drag path the fix relies on (`scroll_until`) therefore reaches the
sound fields at all three window sizes, which is what makes the journey evidence
rather than a macOS accident.

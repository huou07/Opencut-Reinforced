# 2026-11-14 — a 200 % text setting striped the timeline

Last reviewed: 2026-11-14

Scope: the real app on macOS (M5) driven through `scripts/or_ui.py`, and the
harness change that made this measurable at all. Nothing in the suite could
express a text-size preference before this pass: every journey ran at 100 %, so
a layout that only fails for a person with a large system font was invisible.

## What a person saw

At a 200 % text size the editor logged a framework error on **every frame**:

```
A RenderFlex overflowed by 7.0 pixels on the bottom.
The relevant error-causing widget was:
  Column Column:…/apps/or_app/lib/screens/editor_timeline_panel.dart:2880:22
constraints: BoxConstraints(w=151.0, 0.0<=h<=57.0)  size: Size(151.0, 57.0)
```

The overflowing column is a track header: the track name (`V1`) over the clip
count (`1`), inside a lane whose height is fixed at
`const double _timelineLaneHeight = 58`. Two lines of `OrType.tinySize` (11 px)
at the theme's 1.3 line height need 28.6 px at 100 % and 57.2 px at 200 %, so at
200 % the second line was clipped by a pixel and Flutter painted the
yellow-and-black overflow stripe over the lane — for as long as the project stayed
open, on every track.

The 130 % run is clean: the same journey at 1.3 passes, which is why the limit is
worth stating rather than guessing at.

## Fix

The lane height cannot grow: the ruler, the clip bodies, the drag maths and the
clip hit rectangles are all drawn against it, and a taller lane would change what
a drag means. So the header clamps the *text*, not the lane, and derives the
clamp from its own geometry instead of a magic factor:

```dart
const double _trackHeaderMaxTextScale =
    (_timelineLaneHeight - 2) / (2 * OrType.tinySize * 1.3 + 4);
...
MediaQuery.withClampedTextScaling(
  maxScaleFactor: _trackHeaderMaxTextScale,
  child: Column(...),
)
```

A 200 % preference now renders the header at the largest size the lane can state
without painting over the clip beneath it. Everything outside the lane still
honours the full 200 % — this is a deliberate exception with a stated reason, not
a global clamp.

## How it is measured

`apps/or_app/integration_test/or_ui_scenario_test.dart` gained a `text_scale`
field, applied through `tester.platformDispatcher.textScaleFactorTestValue` and
recorded in the transcript:

```json
{ "viewport": {"width": 1280, "height": 800}, "text_scale": 2.0, ... }
```

`scripts/ui_scenarios/first-video-text-200.json` is the whole first-video journey
at 200 % — import, insert, trim, save, export — and **PASSES** (45 steps). Before
the fix the same journey failed at step 13 with the overflow above; after it, the
run log carries **zero** `OR_FRAMEWORK_ERROR` lines.

## Why there is no widget test

A widget test was written first and removed, because it measured the wrong thing:
`flutter test` renders with the Ahem test font, in which every glyph is a square
of `fontSize` width. At 200 % the top bar's label row then overflows by 266 px
horizontally no matter what the app does, so the test would have failed for a
reason the product cannot fix and would have hidden the vertical track-header
defect inside that noise. The integration run renders with the real bundled
fonts, which is the only setting in which this defect exists.

## All three hosts

| Host | Result | Steps |
|---|---|---|
| macOS M5 | **PASS** | 45 |
| Debian i5-13500T (headless Weston, UHD 770) | **PASS** | 45 |
| Windows Core 5 120U (interactive desktop, `schtasks /IT` task `OrT200`) | **PASS** | 45 |

## Limits

- 200 % is the largest setting tested. Above it the header simply stops growing,
  which is the designed behaviour rather than a second failure mode.
- The horizontal overflows the Ahem run reports are not investigated here, because
  Ahem's metrics are not a user's; the real-font run reports none at 200 %.

## HiDPI, the same pass's other missing axis

`text_scale` closed one way the suite had never described a real person's
screen; the other was pixel density. Every journey ran at
`tester.view.devicePixelRatio = 1.0`, which is not what a Mac laptop, a Debian
desktop on a scaled monitor or a Windows machine at 150 % uses.

`device_pixel_ratio` is now a scenario field beside `text_scale`, applied to the
test view and echoed into the transcript. `scripts/ui_scenarios/first-video-hidpi.json`
runs the whole first-video journey at **2880×1800 physical / 2.0 density**
(1440×900 logical) and passes on all three hosts; its screenshots are correctly
1440×900, which is the check that the logical geometry, not the pixel buffer, is
what the layout saw:

| Host | Result | Steps | Screenshot |
|---|---|---|---|
| macOS M5 | **PASS** | 45 | 1440×900 |
| Debian i5-13500T | **PASS** | 45 | 1440×900 |
| Windows Core 5 120U | **PASS** | 45 | 1440×900 |

No defect was found on this axis in this pass. That is a result worth recording
precisely because it was unmeasured before: the claim is now "renders correctly
at 2.0 density", not "has never been tried at 2.0 density".

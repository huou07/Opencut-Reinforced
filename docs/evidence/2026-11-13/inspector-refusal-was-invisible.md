# A refused Apply looked like a dead button

Date: 2026-11-13. Host: macOS, real app, 1280x800.

## What a person saw

Select a clip, type a value the inspector cannot accept into a field, press
**Apply** — and nothing happens. No message, no change to the clip, no change to
the field. The button is indistinguishable from one that is broken, and the person
has no way to learn that the value was out of range.

## Why

The message was written to `_error` and rendered at the end of the scrolling body
(`apps/or_app/lib/screens/editor_inspector_panel.dart`, both the visual and the
audio editors). **Apply lives in a footer pinned below the scroll** — the same file
explains why: at 800x600 the commit bar had to be pinned because Apply itself fell
below the fold. So the message existed in the widget tree, was never in the
viewport, and the person was looking at the footer when it appeared.

Measured: with `X (%)` set to `-20000` and Apply pressed, the text
"Enter values within the supported ranges. Percentages may use decimals." was found
by `scroll_until` after 3 166 ms of scrolling, i.e. it was real but off screen. A
`wait` for it at once timed out. Screen reader users were better served (the block
carries `liveRegion`) but a sighted user saw nothing at all.

## The fix

The footer now renders the message directly above Reset/Apply, and both in-body
error blocks are gone. One error has one home, and it is the surface the person
just pressed.

After: the same step finds the text in 1.7 ms without scrolling, and the screenshot
puts it at y = 532 of 800 with the buttons at y = 592 — the message and the button
that produced it are in one glance.

## Evidence

- `apps/or_app/test/widget_test.dart` "an out-of-range Apply says so next to the
  button that refused": types `-20000`, presses Apply, and asserts the gateway was
  not called, the message exists, it is a descendant of `inspector-commit-bar`
  rather than of `inspector-scroll`, its top is on screen and its bottom is inside
  the bar; then types `25`, applies, and asserts exactly one write of
  `xMilliCanvas == 250` and that the message is gone. **Proven to fail** without the
  fix: `Found 0 widgets with key [<'inspector-error'>]`.
- `scripts/ui_scenarios/inspector-refusal.json` (21 steps, PASS on the real macOS
  app) asserts the text is visible with no scrolling at all; the clearing half stays
  in the widget test, because a `wait_absent` cannot distinguish "cleared" from
  "moved off screen".
- `flutter analyze` clean; `flutter test` 644 passed.

## The second half: the field allowed what the conversion refused

The message was only one of two defects. The numeric fields and the Apply-time
conversion disagreed about bounds: the input formatter for `x`/`y` allowed
±100000 (in percent units) while `_percentToMilli` bounds the *milli* value to
±100000, i.e. ±10000 percent. So the field kept `-20000`, the clip's own limit, and
the conversion refused it — a person could type a value the UI had explicitly
accepted and watch Apply decline it. The helper text under each field said the
same wrong number, so the field told the person a range it did not have.

`_fieldRange(key)` is now the single table both the formatter and the helper text
read, expressed in the field's own units: position ±10000 %, scale 1–10000 %,
rotation ±360°, anchors/crops/opacity 0–100 %, brightness ±100 %, contrast and
saturation 0–400 %, blur 0–128 px. A value outside that range never reaches the
field, and the range shown under it is the range enforced.

What still reaches Apply is text that is incomplete rather than out of range — a
lone `.` — and that is now the case the regression test drives: the formatter
allows it while typing, `_readSettings` cannot convert it, and the message appears
above the button.

## Sequencing note

The two halves were committed separately on purpose: moving the message is a
presentation fix that cannot change any command, while the range table changes what
the fields accept. The first commit's journey and test used `-20000` as the refused
value and pinned the then-current behaviour; the second changed that to `.` and
asserted the field itself now refuses `-20000`. Both statements were true when
written, and the final tree carries only the second.

## Where it was verified

| Host | Journey | Result |
|---|---|---|
| macOS (M5) | `inspector-refusal`, real app, 1280x800 | **PASS**, message found in 1.7 ms with no scrolling, screenshot puts it at y=532 of 800 against buttons at y=592 |
| Debian (i5-13500T) | `inspector-refusal` under headless Weston on the real GPU | **PASS** |
| Windows (Core 5 120U) | `inspector-refusal` in the interactive desktop session via `schtasks /IT` (task `OrRefusal`) | **PASS**, all 19 steps, `RESULT: OR_UI=PASS` |

The `animated-split` journey was also re-run on all three hosts at this revision to
confirm the recut work still holds: 46 steps, **PASS** on macOS, Debian and Windows,
with both halves of the split still reporting `animated`.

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

## A second thing this exposed

The numeric fields and the Apply-time conversion disagree about bounds. The input
formatter for `x`/`y` allows ±100000, while `_percentToMilli` bounds the *milli*
value to ±100000, i.e. ±10000 in the field's own percent units. So the field happily
keeps `-20000` and the conversion refuses it — which is how this defect became
reachable at all, and it means a person can type a value the UI accepted and watch
Apply reject it.

That mismatch is worth closing, but it is a behaviour change to the field contract
rather than a message placement, and the refusal is now at least audible and
visible. Recorded here rather than fixed in the same commit so the two changes can
be judged separately; the regression test pins the current, now-honest behaviour
(`-20000` is accepted by the field, refused by Apply, and said so).

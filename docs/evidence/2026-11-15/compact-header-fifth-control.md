# The compact track header had room for four controls, and gained a fifth

Date: 2026-11-15. Revision before this fix: `e58631d9` (found), fixed in `f69175cd`.

## The defect

The round added a mixer button to every audio track's header. On a 1440 px window
that header is 368 px wide and the button fits. On a compact window it is **272 px**
— `_timelineTrackHeaderWidthFor` — and four controls plus a label already filled
it, so the fifth produced:

```
A RenderFlex overflowed by 25 pixels on the right.
```

The compact guards in `apps/or_app/test/widget_test.dart` caught it in three tests
("compact layout adds tracks through the same command path", "compact media sheet
inserts into an existing track", and the 320×440 journey guard), which is what
those guards exist for. It was a regression introduced this round and it was
invisible on the window the feature was developed in.

## The fix, in two measured steps

1. **Drop the kind icon on a compact width.** The label beside it already reads
   "Audio track A1", so the icon is redundant before a control is. Overflow went
   from **25 px to 9 px.**
2. **Let the mixer button reserve a smaller tap target.**
   `IconButton` reserves 48 px whatever box it is given; `visualDensity:
   VisualDensity(horizontal: -4, vertical: -4)` and a 32 px constraint make it
   reserve less. The remaining 9 px went.

The capability is not hidden at small sizes — the control is still there and still
reachable, which is the same rule as the top bar's save state (spec R10b): what
shrinks is decoration, never a control.

## The other casualty: a test that had stopped tapping what it named

`effect and transition presets fill the inspector before applying` failed with
`Expected: wipe, Actual: none`. The chip was **found** and the tap was **warned
about**, not silently ignored: the inspector's list has grown several sections
this round (colour, mask, chroma key, audio), so a fixed number of 200 px
`scrollUntilVisible` steps stopped with the chip built but past the viewport's
edge, where the tap lands on the list behind it.

The test now calls `ensureVisible` and settles before tapping. That is the honest
fix: the assertion is about a preset reaching the model, and a tap that lands on
the list is not testing that.

## What the guards prove now

| Guard | Result |
|---|---|
| `compact layout adds tracks through the same command path` | PASS |
| `compact media sheet inserts into an existing track` | PASS |
| `effect and transition presets fill the inspector before applying` | PASS |
| `scripts/ui_scenarios/compact-editor-journey.json` | PASS |
| full `flutter test` | **652 passed, 0 failed** |

## Limits

- The 272 px figure is a constant in `editor_timeline_panel.dart`. A narrower
  header would need its own layout, not another constant; nothing here claims the
  header works below a 320 px window, which is the smallest the app asserts.
- The mixer button is now visually smaller than its neighbours on a compact
  header. That is a deliberate trade: room over symmetry, because the alternative
  was losing the control.

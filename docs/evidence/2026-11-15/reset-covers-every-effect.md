# Reset cleared four effects and kept the other eight

Date: 2026-11-15. Revision before this fix: `d3677c34`.

## The defect

The inspector's **Reset** button applied `ProjectTimelineVisualSettings.identity`,
and `identity` listed only the four effect kinds the stack started life with:

```dart
modifiedEffects: {
  ProjectTimelineEffectKind.brightness,
  ProjectTimelineEffectKind.contrast,
  ProjectTimelineEffectKind.saturation,
  ProjectTimelineEffectKind.gaussianBlur,
},
```

Eight effects have shipped since — exposure, temperature, tint, vibrance,
vignette, sharpen, posterize and hue rotate. The bridge writes only the kinds the
caller marks as modified, so Reset wrote those four neutral values and **left the
other eight on the clip**. A button whose entire job is to remove the look kept
eight ninths of it, and reported nothing.

Nothing caught it because every journey in the tree that used Reset started from a
clip whose only effects were the original four.

## The fix

`identity` now marks all twelve kinds, and it writes the stack whole
(`updateEffectStack: true`), so a reset empties the list rather than depending on
every value happening to be neutral. It also raises the bypass flag: a reset clip
has no entries to bypass, and leaving a mask behind would point at nothing.

## The journey

`scripts/ui_scenarios/effect-reset.json` (34 steps): add **brightness 10** and
**exposure 1 stop**, apply, save, read the file (both kinds present), press Reset,
save, and assert the file has **no first effect** and no brightness amount at all.
The second effect is exposure on purpose — one of the eight identity used to
forget.

**Proven red** by restoring the four-kind set and dropping `updateEffectStack`:

```
step 33 (expect_file_json) still_present: expected … settings.value.effects.0 to
be absent but it is {kind: exposure, value: {stops_milli: 1000}}
```

## Two mistakes in the test itself

1. The first version put the exposure field at `10`, which the panel refuses
   because exposure is authored in **stops** (`-4..4`); the apply never happened
   and the journey failed for a reason that had nothing to do with Reset. It is
   `1` now.
2. The first journey added a **reorder** stage before the reset, and its row keys
   are effect *kind codes*, not indices — `inspector-effect-row-5` did not exist
   because the second effect was contrast (code 2). The reorder claim moved to its
   own journey, `scripts/ui_scenarios/effect-reorder-remove.json`, and this one
   does only what its name says.

## Related, same page of the panel

`Reset` and the effect *stack* rows are the two places where "remove" has to be
expressible. The stack rows gained move-up, move-down and remove in `54c0a00b`;
the CLI's `--clear-effects` already emptied the list and cleared the mask. Reset
was the last one still writing values instead of an arrangement.

## Limits

- The evidence page first claimed Reset did **not** clear the blend mode, mask or
  chroma key, on the reading that `identity` does not raise those flags. That
  reading was wrong: `updateBlend`, `updateMask` and `updateChromaKey` are raised
  unconditionally by the gateway on every visual write, so Reset clears all three.
  `scripts/ui_scenarios/effect-reset-mask.json` now proves it — an ellipse mask
  and a multiply blend are applied and read back from the file, Reset is pressed,
  and both are absent afterwards. **A claim written from reading code is not a
  claim until something has run it.**

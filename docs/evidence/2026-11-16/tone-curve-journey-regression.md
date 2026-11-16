# A journey that another slice broke, and the harness rule it exposes

Last reviewed: 2026-11-16

## What happened

Re-running `scripts/ui_scenarios/tone-curve.json` on the Windows desktop produced

```
step 16 (enter_text) error: {'key': 'inspector-visual-curve_blue'} - Bad state: No element
```

and the same failure reproduced on macOS, so it was not a platform difference. The
journey had **passed** when the tone-curve slice shipped; the slice after it — the
per-channel curve graphs — made the inspector taller, and the blue channel's field
moved past the point where the lazily built list stops materialising rows.

`enter_text` does call the harness's `_scrollIntoView`, but that can only reach a
widget that exists. A lazily built list has not built a row that is far below the
viewport, so the finder is empty and scrolling cannot start. The step that types
into an off-screen field must therefore scroll **first**, which is what
`scroll_until` does: it steps the named scrollable until the key appears.

The fix is one inserted step before the blue field, with `dy: -260` and 14 steps —
the same shape the LUT and wheel journeys already use.

## The rule this makes explicit

**A journey is only evidence for the build it ran against.** Adding rows above a
field another journey types into can break that journey without touching a line of
its scenario, and the break is silent: nothing runs the older journeys when a new
slice lands. Two habits follow, and both are now part of how these scenarios are
written:

1. A journey that types into a named field **scrolls to it first**, by key,
   instead of relying on `enter_text`'s own bring-into-view. The scroll is a
   statement about where the field is, and it either succeeds or names the key it
   could not find.
2. Every slice that changes the inspector's layout re-runs the journeys that touch
   the inspector — not only the one it added. The cost is one harness run per
   journey, and the alternative is a green suite that no longer reflects the
   product.

## Verification

- `tone-curve.json` now has 28 steps (was 27) and reports **PASS on macOS**.
- Re-run on Windows: **PASS**, which also removes the last platform caveat that
  page carried.
- `effect-library.json` re-ran unchanged and still reports **PASS**, which
  separates "the layout moved" from "the library broke".

# A harness budget that turned a layout change into a broken journey

Last reviewed: 2026-11-16

## The symptom, twice

`effect-reset.json` failed with

```
step 14 (scroll_until) error: {'key': 'inspector-visual-brightness'}
  - scroll_until: no widget matched {key: inspector-visual-brightness}
```

The field exists. The journey had passed when it shipped. Two slices later — colour
wheels, then tone curves — the inspector grew **above** the effects section, and
the same scenario could no longer reach it.

## Root cause, measured rather than reasoned

The op dragged the named list a fixed number of times:

```dart
final delta = (step['dy'] as num?)?.toDouble() ?? -600;
final limit = (step['steps'] as num?)?.toInt() ?? 12;
for (var attempt = 0; attempt < limit; attempt++) { … tester.drag(scroller, Offset(0, delta)); … }
```

`effect-reset` asked for **16 steps of 260 px = 4 160 px** of travel. The
instrumented run showed the list moving `0.0 → 260.0 → 520.0 → …` sixteen times
and stopping at 4 160 px against a content height of 11 152 px, with the
brightness field still below. So the budget, not the app, was the failure.

Two further facts came out of the same instrumentation and are the reason the fix
is shaped the way it is:

1. **A pointer drag is not a reliable way to travel.** A `-600 px` drag reached the
   field where a `-260 px` drag never did, because a drag that starts on a
   pointer-capturing patch — the tone-curve graph, a colour-wheel pad — is
   swallowed by that widget and the list does not move.
2. **The content height changes as the list builds.** `maxScrollExtent` read
   3 561.9 px on the first attempt and 11 152.7 px six attempts later, because
   rows are materialised as they come into view. A budget computed from the height
   would be wrong for the same reason a fixed count is.

## The fix

`scroll_until` now travels **by scroll position** and stops when either condition
holds:

- the target exists, in which case `ensureVisible` finishes the job, or
- a jump moves nothing (the list is at its end), in which case the step fails with
  the selector it could not find — an honest failure, not a timeout.

`dy` keeps its meaning as a **drag** amount, so the offset moves by `-dy`; every
existing scenario keeps working unchanged. The materialising height is handled by
re-reading `maxScrollExtent` on each attempt instead of clamping against a stale
one.

## Verification

Twelve journeys that use `scroll_until`, re-run one at a time on macOS after the
change, all **PASS**: `lut-look`, `colour-wheels`, `track-mixer`, `blend-mode`,
`mask-shape`, `chroma-key`, `tone-curve`, `effect-library`, `effect-preset`,
`effect-reset`, `curve-editor`, `scopes-panel`.

`effect-reset` now completes in 34 steps and asserts what it always asserted: the
saved project carries no effect after Reset.

## What this changes about writing a journey

A scenario should name **what it wants**, not how far it thinks the product is
from it. The number of drags to reach a field is a property of today's layout; the
field's key is a property of the product. The harness now depends on the second.

# What a drill-in edit costs

**Date:** 2026-12-02
**Question:** a scoped command swaps a held sequence's timeline into the root slot, runs the
ordinary dispatch table, swaps it back, and then re-validates the WHOLE registry — every held
sequence's timeline, every held sequence walked from itself for compound cycles. A drill-in is how
a person edits a nested shot. What does that cost per edit?

Nobody had measured it. The number decides whether the scoping machinery needs to be cheap for the
common case, and a wrong answer in either direction is expensive: an assumed-fast design puts a
stutter in the editor, and an assumed-slow one adds a cache that then has to be invalidated.

## Measured

`crates/or_core/tests/sequence_edit_cost.rs`, release build, 40 rounds of `timeline.clip.update`
— a text retype — on a project with one root text clip and one shot holding a text clip. The SAME
verb on both levels, so the difference is the scoping machinery and not the command.

    root=0.013ms scoped=0.048ms delta=0.035ms ratio=3.82
    root=0.013ms scoped=0.049ms delta=0.036ms ratio=3.86
    root=0.013ms scoped=0.049ms delta=0.036ms ratio=3.88

Three runs agree to within 1.5 %. A later pair of runs, taken after a rebuild, read
`scoped=0.086ms` and then `scoped=0.046ms` — the first is a cold-cache run and the second matches
the three above, which is why the number quoted is the warm one and why a single sample was not
used. A ratio of ~3.8 looks alarming and is not: the absolute cost of
scoping is **35 microseconds**, and a person typing at their fastest produces about one input every
125 milliseconds. The registry re-validation is bounded by the number of held sequences (at most
256 by `MAX_HELD_SEQUENCES`), and this fixture holds one sequence with one clip — so the number
here is the FLOOR, not the worst case.

## What this decided

Nothing needs caching, and no fast path was added. The floor is 35 µs against a 125 ms input
interval, or 0.03 % of a keystroke; a cache would have to be invalidated on every edit to the
registry and would cost more thought than it saves.

## What this does NOT claim

- **The fixture is one sequence with one clip.** A project at `MAX_HELD_SEQUENCES` (256), each
  holding clips, re-validates all of them per scoped edit. That number is unmeasured, and the
  linear shape means it is the one that could matter: 256 × the per-sequence walk, per keystroke.
  If a project ever gets there, this page is the thing to re-read.
- Debug builds are ~4× slower in absolute terms (0.024 vs 0.013 ms for the root edit), which is why
  the number quoted is the release one.
- The measurement is in-process. A real keystroke also crosses the bridge and the UI, which this
  does not include.

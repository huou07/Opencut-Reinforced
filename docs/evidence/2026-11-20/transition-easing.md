# Transition easing: how a join spends its time

**Date:** 2026-11-20 · **Slice:** matrix row 85 (`Direction, easing per transition`) ·
**Commit:** this one.

## The gap

The matrix said `PARTIAL — the kind names the direction (PushLeft); there is no
separate field`. Fourteen kinds shipped and every one of them spent its length
evenly, so "a whip pan that starts slowly" or "a dissolve that arrives and
settles" was not expressible. A transition was fully described by two values —
its kind and its length — and one of the two things a person tunes on a real cut
was missing.

## What an easing is, and what it is not

An easing is not a direction. `PushLeft` says which way a picture travels;
`Later` would be a new KIND. The easing says how fast the join gets from one end
to the other, and it applies to every kind, which is why it lives on
`TransitionReference` rather than inside any one kind's parameters.

It is also not a curve editor. Four curves ship: `linear` (Steady), `ease_in`
(Accelerating), `ease_out` (Settling), `ease_in_out` (Deliberate). They are
quadratic rather than cubic because at a quarter of a second a third-order curve
is indistinguishable from a second-order one on screen, and because the
quadratic pair composes into an ease-in-out that is exactly its own two halves —
a property a lane can check, and the one thing a fixed set buys over a freeform
spline: there is nothing to get wrong by hand.

## The invariant that mattered more than the curves

`TransitionArrival` is a declared contract with the renderer: it says what a
transition looks like at the instant it begins. A fade through black must begin
at black; a light leak must begin as its own warm colour. So every curve MUST
leave both endpoints exact — `shape(0.0) == 0.0` and `shape(1.0) == 1.0` for
every variant, and clamping keeps that true outside the interval too. That is
the first lane, and it is the reason a cubic with a spring or an elastic
overshoot is not in the set: those are the curves that move their endpoints and
turn an arrival state into a suggestion.

## The outgoing complement

A transition is drawn at a progress in basis points. For an incoming transition
the progress is the shaped fraction elapsed. For an OUTGOING one it is the
COMPLEMENT, `1 - shaped`, because the picture at the end of a clip is on its way
out: at half way through, half of it should be gone whatever the curve does.

Without the complement an accelerating outgoing join decelerates — the same
curve read backwards — and the defect is invisible in the code because the
symmetric curves (`linear`, `ease_in_out`) look the same either way. The lane
that catches it asserts both directions at the same instant for all four curves
and requires them to sum to 10 000, so any asymmetric curve that is not
complemented fails.

## One place for the arithmetic

`TransitionReference::progress_at(elapsed, entering)` owns the exact-rational
division, the clamp, the curve and the complement. `preview.rs` reaches it
through a one-line shim, `progress_for`, because the preview and the export both
build `VisualTransition`s through `clip_transitions` and a second copy of the
arithmetic there would let the two disagree. The three preview lanes substitute
the shim to prove the rule is actually consulted: a mutant that recomputed a
straight line passed every domain lane and failed at the picture (`left: 2500
right: 625`).

## The file is compatible, and says so

The field is `#[serde(default, skip_serializing_if = "is_linear_easing")]`: a
steady join writes no `easing` key at all, so a project written before easing
existed opens, draws and re-saves byte-compatibly, and no schema version was
bumped. A hand-written `"easing": "ease_out"` reads back as itself. The
`TransitionPreset` store carries the same field with the same rule, and the CLI
listing, the `get`/`save` output and the bridge view all report the curve
explicitly — a listing is read by a program that decides what to draw, and a
missing key would make it guess.

## What was measured

Real verbs on `/tmp/te/t.orproj` (one 3 s text clip):

```
$ or timeline set-clip-visual --project t.orproj --clip d515e405… \
    --transition-in whip_pan:1/3:ease_out --json
{ "duration": { "denominator": 3, "numerator": 1 },
  "easing": "ease_out", "kind": "whip_pan" }

$ or timeline set-clip-visual … --transition-in wipe:1/2
{ "duration": { "denominator": 2, "numerator": 1 }, "kind": "wipe" }   <- no easing key

$ OR_PRESET_ROOT=/tmp/tpr or effects transitions save … --name "Settling whip" --json
{ "duration": { "denominator": 3, "numerator": 1 },
  "easing": "ease_out", "file": "/tmp/tpr/transitions/settling-whip.json",
  "kind": "whip_pan", "name": "Settling whip", "slug": "settling-whip" }
```

An unknown easing is a usage error naming all four, not a silent `linear`:
`--transition-in must be KIND:NUM/DEN or none` when the kind is unparseable and
`easing must be one of linear, ease_in, ease_out, ease_in_out` otherwise.

## The lanes, and what they cost

Seven domain lanes, one preset lane, three preview lanes, one CLI lane, one
bridge-view lane and two widget lanes. Four mutants were proven red; one was not,
and it is the interesting one:

1. **`EaseInOut` made identical to `Linear` SURVIVED all seven domain lanes.**
   The lane asserted only symmetry at the middle — and a straight line is 0.5 at
   the middle too. The lane now also asserts the lag at a quarter and the lead at
   three quarters, which is the property that actually distinguishes a deliberate
   curve: `a deliberate join must still be behind a quarter through: 0.25 against
   0.25`.
2. The outgoing complement dropped: `an outgoing join must fade what is left, not
   what has passed`, `left: 625 right: 9375`.
3. The preset's stored curve discarded on read: `and reaches the clip`.
4. The preview recomputing a straight line instead of asking the domain:
   `an accelerating join must be behind a straight one a quarter through`, `left:
   2500 right: 625`.
5. The panel choosing a curve without marking the transition written:
   `Expected: true Actual: <false>`; and applying a saved preset without its
   curve: `Expected: ProjectTimelineTransitionEasing.settling Actual:
   ProjectTimelineTransitionEasing.steady`.

Two lane expectations were also WRONG first and were corrected rather than
made to pass: the outgoing instant was written at three seconds (the very start
of a two-second... one-second join, where the complement is zero) and the
zero-length case was written at a time outside the transition window, where it
was never reached at all.

## What this is not

- No authored cubic, no per-clip curve editor: four fixed curves.
- No animated preview of a curve in the picker (its own matrix row).
- No separate direction field: a `PushRight` is a new kind, not an easing.
- No per-keyframe easing on the transition — the curve shapes the transition,
  not the keyframes inside a clip.

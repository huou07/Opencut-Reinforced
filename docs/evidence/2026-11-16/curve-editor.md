# The tone curve is a shape you drag

Last reviewed: 2026-11-16

`0:0,128:150,255:255` in a text field is a complete way to store a curve and a poor
way to express one. A curve is a shape, and the point of the control is to bend it
while watching the picture — so the inspector now draws the curve and lets a
pointer shape it, with the text field kept beside it because a script and a paste
still need it.

## The design decision that keeps the graph honest

The engine evaluates a **monotone cubic** (Fritsch–Carlson) per input level, not a
Bézier chain. A painter that drew the same points as Bézier control points would be
a second implementation of the shape, free to drift — and the drift would be
invisible until an export disagreed with the graph. Instead the painter **samples
the same interpolant at every horizontal pixel**. The two implementations are
pinned against each other by a test that reads the engine's own answers
(`0, 47, 90, 122, 150, 210, 234, 255` for the five-point curve the test uses) and
fails if the Dart sampler drifts by a single level.

## Two defects the journey found, both in my own code

**1. The gesture never arrived.** The first version used a `GestureDetector` with
`onPanUpdate`. Inside the inspector's scroll view a vertical pan is claimed by the
scroll recogniser first, so the graph received nothing: the journey reported
`3 points` missing while the drag had visibly happened. The fix is a raw `Listener`
with `onPointerDown`/`onPointerMove`, which sees the pointer regardless of who wins
the gesture arena. This is the **same defect the colour-wheel pad had**, found the
same way — by a journey that asserts what the app *wrote*, not what it painted.

**2. The gesture lost its own handle.** With pointer events in place the drag
still ended on two points. A press off the curve adds a handle and then drags it,
but `_dragTo` rebuilt the list from `widget.points` — which only becomes this
gesture's list on the next frame. So the first move read the *old* two points and
wrote them back over the handle the press had just created. The fix is a working
copy seeded on `onPointerDown` and cleared on `onPointerUp`, so one gesture is one
statement no matter how the frames fall. Measured after the fix: the saved project
holds `0:0, 128:191, 255:255`.

## What the editor guarantees

- A handle is squeezed between its neighbours rather than allowed to pass them, so
  the list the editor writes is always a function — the validator never sees an
  invalid curve from a drag.
- Pressing off the curve adds a handle there and drags it, so a person does not
  have to find a dot before they can shape the curve.
- `Straighten` reduces the curve to its two endpoints, and the panel's existing
  `Make linear` still clears the text form.
- The point count is shown as text (`3 points`) so both a person and a journey can
  see the list's size without reading the graph.

## Proven able to fail

- `scripts/ui_scenarios/curve-editor.json` drags the graph and asserts the saved
  project holds `curves.master.points[1] = {128, 191}`; it fails at the `3 points`
  assertion when the editor is reverted.
- `apps/or_app/test/curve_editor_test.dart` (seven tests) pins the parse/format
  round trip, the malformed-pair tolerance, the sort, the monotonicity across all
  256 levels, symmetry, and the eight sampled levels the engine produces.

## Limits

- Every channel now has a graph; the panel is longer for it, and a person scrolls
  to reach the table and the chroma key. A collapsing per-channel section would
  be the next ergonomic step, not a correctness one.
- The graph is 240×160 logical pixels with no zoom or numeric entry per handle. A
  precise level still means typing it in the field beside the graph.
- The journey ran on **all three hosts**: macOS PASS, Debian PASS, Windows PASS.
- Only the master curve's graph is covered by the journey; the three per-channel
  graphs share the same widget and are wired identically, but no journey drags
  them yet.

# A transition picker that showed names, and the two defects drawing it exposed

**Date:** 2026-11-20 · **Slice:** matrix row 86 · **Commit:** this one.

Row 86 read `| Transition preview in a picker | PARTIAL | chips with names | no
animated preview in the picker |`. The renderer could already draw a join at any
progress — `process_visual_rgba` takes a `VisualTransition { kind,
visibility_basis_points, entering }` — so the gap was not rendering capability. It
was that nothing turned "which one is called Whip pan" into "what does a whip pan
look like".

## What was built

One function and one widget.

`or_render::transition_preview(kind, progress_basis_points, width, height)` runs the
renderer's own transition pass on the reference picture at a stated progress. It
refuses a progress past 10 000 rather than clamping, because a caller asking for
10 001 basis points has a unit bug and a clamp would hand back a picture that is not
the one it asked for.

`TransitionPreview` (apps/or_app/lib/screens/transition_preview.dart) asks that
function for sixteen frames across one pass, drawn over a checkerboard so a join
that clears the frame reads as transparency rather than as a black frame. The
bridge function `preview_transition` travels the kind as its wire name and refuses
an unknown one, because a picker that silently showed a dissolve when asked for a
burn would be the one surface in this tree that lies about what will be rendered.

It is mounted under `Pace in` in the inspector, keyed `transition-in-preview`.

**What this is NOT: a join between two different clips.** OR's transitions are a
per-layer visibility pass, not a two-input blend. The frame returned is the
*incoming* picture going through the transition. A picker has no outgoing clip to
hand it, and inventing one would demonstrate a behaviour the export cannot
reproduce — the exact failure a "swatch that cannot lie" rule exists to prevent.

## Defect 1 — the dissolved lane measured the wrong quantity

The first lane counted pixels with a non-zero alpha and asserted a half-way
dissolve sits between none and all:

```
a half-way dissolve must be a partly arrived frame, got 2304 of 2304
```

That number is not a bug. A dissolve **scales alpha**; it does not clear pixels, so
every pixel is still "visible" at 50 % — the frame is half transparent, not half
empty. Counting non-zero alpha answers *has anything been cleared*, which is the
right question for the wipe family and the wrong one for a dissolve.

The lane now measures `opacity()` — total alpha over a full frame — and asserts
0.5 ± 0.01 at half progress. Two more properties were added at the same time: a
wipe reveals strictly more as it goes (0.25 < 0.5 < 0.75 by pixel count), and a
size/past-the-end pair.

## Defect 2 — a looping preview settles never

The first version called `_controller.repeat()`. Three existing lanes then failed:

```
pumpAndSettle timed out
```

`pumpAndSettle` waits for a frame where nothing is scheduled; a repeating animation
schedules one forever, so every lane that draws the inspector timed out. That is
the *measurement*, not the reason: the reason is that a docked panel repainting
forever is also wrong in the product — a join is a movement you watch once while
choosing.

So the animation runs **once**, and a replay button (key
`transition-preview-replay`) asks for it again. Proven by putting `repeat()`
back — "pumpAndSettle timed out" — and taking it out again.

## The lanes

| lane | what it pins |
|---|---|
| `a_dissolve_arrives_from_nothing_to_everything` (or_render) | 0 opacity at 0, exactly 1.0 at 10 000, 0.5 ± 0.01 at 5 000 |
| `a_wipe_reveals_more_of_the_frame_the_further_it_has_gone` (or_render) | 2 500 < 5 000 < 7 500 by visible pixels |
| `the_frame_is_the_size_that_was_asked_for` (or_render) | the buffer is `w * h * 4` |
| `a_progress_past_the_end_is_refused_rather_than_clamped` (or_render) | 10 001 is an error |
| `a_transition_preview_encodes_and_an_unknown_kind_reports_itself` (bridge) | a real PNG header; `TRANSITION_NOT_FOUND` for a name nothing draws |
| `the_preview_draws_the_progress_it_was_given` (bridge) | 1 % and 99 % are different pictures |
| `the join is drawn through, and the last frame is the whole picture` (widget) | all four steps asked for, including `10_000` |
| `a_paused preview asks for the first frame and stops there` (widget) | one frame, not a slow one |
| `changing the kind throws away the frames the old kind drew` (widget) | the new kind is drawn |
| `a join that cannot be drawn says so instead of showing an empty frame` | the failure sentence, not a grey tile |
| `with no join chosen the tile explains itself` | the empty-state sentence |
| `effect and transition presets fill the inspector…` (extended) | `transition-in-preview` is mounted after a pick |

## Proven red (six)

1. `transition_preview` ignoring its progress (`visibility_basis_points: 10_000`) →
   two or_render lanes fail: `a wipe must reveal more as it goes: 2304 then 2304`
   and `a dissolve at no progress is a frame nothing has arrived in yet`.
2. The bridge parsing a hard-coded `"wipe"` → `an unknown kind must not be drawn as
   something else`.
3. `_progressFor` dividing by `steps` instead of `steps - 1` → the last frame never
   reaches 10 000 → `every step of the join must be drawn, including the last`.
4. `_start` ignoring `paused` → `a paused preview is one frame, not a slow one`.
5. `didUpdateWidget` keeping the frame cache across a kind change → the new kind is
   never asked for.
6. The inspector's `TransitionPreview` deleted → the extended preset lane fails.

## What this changed in the matrix

Row 86's stated gap was "no animated preview in the picker", and that gap is
closed: a person choosing a join now watches it arrive. The row stays `PARTIAL`,
because the previews that do not exist are still absent and are worth naming
rather than hiding behind the one that does:

- it previews the **incoming** join only; there is no side-by-side
  outgoing/incoming demonstration, because OR has no two-input transition to
  demonstrate;
- there is no scrubbing — you watch the pass or replay it, you cannot drag
  through it;
- a **saved** transition preset is not previewed before it is applied, so the
  still-unverified thing is the one a person made themselves;
- the tile is a fixed 16:9 reference picture, not the clip's own frame, so a
  person cannot see a join against their own footage from here.

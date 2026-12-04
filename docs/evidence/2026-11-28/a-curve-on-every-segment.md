# A curve on every segment

Date: 2026-11-28

## What was there

`MotionAnimation` held one `easing` and one optional `easing_curve` for the whole
track. `sample_animation` applied that one curve to every segment between the
track's keyframes.

That is a good default and it is what every authored scene in the tree uses. It
is not what an interchange format stores: a Lottie keyframe carries its own
temporal ease (`o`/`i` in its JSON), so a real animation mixes an ease-out
entrance, a linear hold and a bounce exit inside ONE property track.

## What was built

- `MotionKeyframe.easing` and `MotionKeyframe.easing_curve`, both optional, schema
  **version 6**. The segment STARTING at a keyframe uses them and falls back to
  the animation's values otherwise, decided in one place —
  `sample_animation`'s
  `let curve = start.easing_curve.or(animation.easing_curve)`.
- The curve rule was factored into one predicate (`easing_curve_is_valid`) and
  one sentence (`EASING_CURVE_RULE`) shared by the animation, the keyframe and
  the camera, so three copies of the same bounds cannot drift.
- A keyframe's curve is refused at the keyframe's own diagnostic path, so a
  reader is sent to the segment that is wrong rather than to the track.

## The measurements that shaped it

| Question | Answer |
|---|---|
| Does a segment follow its own curve? | at 1 s of a 0–2 s segment, `ease_curve([0.0, 0.9, 0.2, 1.0], 0.5)` = **0.984**, against **0.75** for the named ease-out and **0.5** for linear |
| Does the NEXT segment fall back to the track's easing? | yes — the 2–4 s segment lands on **0.500** at 3 s, exactly the linear midpoint |
| Is a bad keyframe curve refused at its own path? | `/animations/0/keyframes/0/easing_curve`, code `MOTION_INVALID_EASING_CURVE` |
| Does a version 5 document grow a key? | no — `serde_json::to_string` on a parsed version 5 scene contains no `"easing_curve"` |

## Sabotages proven red

Both mutants were reverted from a backup; each turned exactly one lane red:

| Mutant | Result |
|---|---|
| `sample_animation` reading the animation's curve only (`start.easing_curve.or(...)` removed) | red: `a_keyframe_easing_governs_only_the_segment_that_starts_at_it` |
| the per-keyframe curve check removed (`if false && ...`) | red: `a_keyframe_curve_that_is_not_a_function_of_time_is_refused_by_its_own_path` |

## Test gaps

No per-version golden-frame comparison is automated; the version 5 lane asserts
parse, validate and re-serialise, not pixels. A keyframe's `easing` (the named
variant) is exercised only through the fallback path, because no importer writes
it yet — the Lottie importer is the increment that will.

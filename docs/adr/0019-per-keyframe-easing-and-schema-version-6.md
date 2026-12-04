# 0019 — Per-keyframe easing, and schema version 6

Status: Implemented (schema version 6, 2026-11-28)

Date: 2026-11-28

## Context

`MotionAnimation` carried ONE `easing` and one optional `easing_curve` for the
whole track, applied to every segment between its keyframes. That is the right
default and it is what every authored scene in the tree uses.

It is not what an interchange format stores. A Lottie keyframe carries three
separate handles: an outgoing spatial control, an outgoing TEMPORAL ease
(`o` in the JSON) and the incoming ease on the next keyframe (`i`). The temporal
pair is a cubic Bézier curve `[x1, y1, x2, y2]` per SEGMENT, and a real
animation mixes them freely — an ease-out on the entrance, a linear hold, a
bounce on the exit within the same property track.

So the moment Lottie import becomes a real feature, the track-level curve
becomes the lossy part of the schema: an importer would have to pick one curve
per track and flatten every other segment into it, which is exactly the
"approximated rather than reported" behaviour ADR 0017 refuses for shading.

## Decision

- `schema_version` becomes **6**. Versions 1–5 keep parsing and render exactly
  as they did, because both new keys are optional and their absence means
  "the animation's own easing governs this segment".
- `MotionKeyframe` gains `easing: Option<MotionEasing>` and
  `easing_curve: Option<[f64; 4]>`, and the segment that STARTS at a keyframe
  uses them when present, falling back to the animation's values otherwise.
  The rule is applied in one place, `sample_animation`, so a keyframe cannot
  be honoured by the evaluator and ignored by an inspector.
- A keyframe's curve is held to the same rule as the animation's — finite, with
  both x components inside `0..=1`, so it stays a function of time — and its
  refusal names the KEYFRAME's own path
  (`/animations/0/keyframes/0/easing_curve`) rather than the track's.
- The last keyframe's easing is unused and that is stated rather than banned:
  validating "a curve on the final keyframe must be absent" would refuse a
  document that round-trips through an interchange format, and the value is
  harmless. It is simply never read, because no segment starts there.
- The rule sentence is one shared constant (`EASING_CURVE_RULE`) and one shared
  predicate (`easing_curve_is_valid`), so the animation, the keyframe and the
  camera cannot drift apart in wording or in bounds.

## Rejected alternatives

- **Flatten to one curve per track at import.** Cheapest to write and wrong in a
  way a viewer cannot see: two thirds of a mixed-easing animation would move at
  the wrong speed, and nothing would say so.
- **A whole `keyframe_easing` sub-object on the keyframe.** A second spelling of
  two keys the animation already has, for no extra expressiveness.
- **Store the Lottie handles verbatim (`i`/`o` as `{x, y}` maps).** Those are
  handle COORDINATES in Lottie's own space, not a curve this product can solve;
  converting once at import and storing the product's own value keeps the
  renderer free of a second format's conventions.
- **Bake the easing into extra keyframes.** It would multiply the keyframe count
  on every import and turn an editable curve into numbers nobody can edit.

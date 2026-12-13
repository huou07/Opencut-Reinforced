# A keyframe that steps

Date: 2026-12-14. Host: local Debian, the development bundle on `:99`.

Effects-audio's keyframe set had six easings and no way to say "hold, then
jump": every interpolation travelled between its two points, so a counter digit,
a typewriter reveal or a light switching on had to be faked with two same-value
keyframes and an exact segment boundary. `KeyframeEasing::Constant` closes that
hole as a seventh easing (`constant` on the wire, `Constant (hold)` in the
inspector):

- `crates/or_core/src/timeline.rs`: the variant, `ALL` (now seven), `wire_name`
  and `shape` — `permille >= 1_000` is `1.0`, every earlier fraction is `0.0`,
  so the earlier keyframe holds across the whole segment and the value steps at
  the next point. `constant_holds_the_earlier_value_then_steps` measures 1/4, 1/2
  and 999/1 s at the earlier value and 1 s at the next (2 core tests pass with
  `cargo test -p or_core --lib constant`).
- The wire is additive: old projects still name the six they always did, and a
  file written today with a step reads back as a step.
- CLI and bridge accept the name and now list it in their refusal text
  (`or timeline add-keyframe … --easing constant` wrote
  `"easing": "constant"` into the copied project and `or project audit --file`
  read it). The bridge's `ProjectKeyframeView` doc lists it.
- The page and the inspector share `ProjectKeyframeEasing`, so one chip appears
  in both: `a keyframe can be set to step instead of travel` taps
  `animation-dialog-easing-constant`, saves, and reads `ProjectKeyframeEasing.constant`
  back off the fake host, with the chip labelled `Constant`; the wire round trip
  is `a step easing survives the trip in both directions` (4 tests in that file
  pass, and `flutter analyze` is clean).
- The rebuilt page carries the label: the staged `main.dart.js` in
  `bundle/data/web/` contains `Constant (hold)`.

Not done: a per-keyframe custom Bezier remains deferred, so a curve that leaves
its line still needs one of the closed-form easings. This row is a step, not the
curve editor.

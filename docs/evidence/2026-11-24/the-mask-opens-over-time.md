# The mask opened over a shot

Date: 2026-11-24
Class: VERIFIED_BEHAVIORAL (core, bridge, CLI, widget), NOT RUN on macOS and Windows
at this revision.

## Observed

Capability-matrix priorities row 2 — "Adjustment layers and per-pixel matte export"
— ended with one named gap:

> What remains is **animated masks**.

The mask itself was complete for a static shot: a closed typed shape with a centre,
a size, a rotation, a feather and an inversion flag, drawn by `mask_coverage` in the
WGSL and mirrored by `mask_coverage_cpu`, with six GPU lanes on its geometry and,
since `2c71ca34`, a viewer overlay that places it with the pointer. Its own doc
comment said why it could not move:

> Times are not involved — a keyframed mask would be a second animation domain, and
> this one is deliberately static for now.

## What it actually was

Not a missing renderer. The compositor already received a `Mask` per layer, and the
preview already sampled one animation — `ClipAnimation` — for the transform and the
opacity of every frame. The mask was static because nothing sampled it, and because
`ClipAnimation` had six channels and none of them was a mask number.

The design question was which parts of a mask MAY animate. A keyframe holds one
`i32` (`Keyframe { at, value, easing }`), so:

- centre X, centre Y, width, height and rotation are numbers and became five
  channels;
- the shape (`Rectangle` or `Ellipse`) and the inversion flag are not numbers and
  stayed static, because an animation that described them would be a second mask
  rather than a parameter of this one.

That split also decides the empty case without a special rule: the channels move the
mask a clip already has, so `sample_mask(None, …)` is `None` and an unmasked clip
stays unmasked however many mask keyframes it carries. The inspector reads the same
fact and offers no mask channel on a clip without a mask — an "Add" button there
would write keyframes no frame reads.

## The change

`ClipAnimation` gained five `#[serde(default)]` channels:

```rust
pub mask_centre_x_basis_points: KeyframeTrack,
pub mask_centre_y_basis_points: KeyframeTrack,
pub mask_width_basis_points: KeyframeTrack,
pub mask_height_basis_points: KeyframeTrack,
pub mask_rotation_milli_degrees: KeyframeTrack,
```

Every one is `#[serde(default)]`, which is the whole compatibility story: a project
written before this reads unchanged, and `CURRENT_PROJECT_SCHEMA_VERSION` stays 13 —
the same route `Crop`, `Mask` and `ChromaKey` took. `is_empty`, `is_valid_for_duration`
and `recut` each gained their arms (bounds 0–10 000, 1–20 000 from
`Mask::MAX_SIZE_BASIS_POINTS`, and ±`Mask::MAX_ROTATION_MILLI_DEGREES`), and the three
samplers clamp, because an easing may overshoot its segment while `Mask::is_valid`
refuses a shape past its own bound — a sampled rotation of 400° would turn a legal
animation into a clip the validator rejects.

`preview.rs` grew `animated_mask(animation, mask, timeline_start, time)` beside
`animated_settings`, and it is called at all four places a mask reaches a layer: the
RGBA branch, the NV12 branch, the text-clip branch, and the adjustment layer's
`mask:` field. The NV12 branch previously carried no mask at all — it only sees clips
that cover the output, where the mask is absent or the identity — and it now threads
one, because the two decoders must not disagree about a layer that has one.

`moves_geometry` gained `animation.animates_mask()`. A moving mask changes which
pixels the layer paints, so the text scissor — taken from the rest pose — would cut
the moving shape off. The direct-path guard needed no change: it already refuses any
clip whose `animation.is_empty()` is false, and a mask-animated clip is no longer
empty.

The surface is the CLI's existing keyframe verb, so an agent that can move a clip can
also open a mask over it:

```
or timeline add-keyframe --clip ID --channel mask_width --at 0/1 --value 1
or timeline add-keyframe --clip ID --channel mask_width --at 2/1 --value 10000 --easing ease_out
or timeline clear-animation --clip ID --channel mask_width
```

and the inspector's ANIMATION section draws the five rows on a masked clip, seeded
from the mask the clip already cuts with rather than from a default that would jump
the shape on the first keyframe.

## Proof

| Lane | What it holds down | Result |
|---|---|---|
| `crates/or_core/src/timeline.rs::a_mask_channel_moves_the_shape_the_clip_already_has` | a keyed width reaches the sampled `Mask` | pass |
| `::mask_channels_cannot_give_an_unmasked_clip_a_mask` | `sample_mask(None, …)` is `None` | pass |
| `::an_inert_mask_animation_leaves_the_mask_untouched` | an empty channel returns the static mask | pass |
| `::mask_validation_refuses_a_centre_outside_the_layer_and_a_size_of_zero` | 10 001 rejected, width 0 rejected | pass |
| `::a_sampled_mask_rotation_never_leaves_the_range_the_validator_accepts` | an overshooting easing is clamped | pass |
| `crates/or_app_bridge/src/preview.rs::a_mask_channel_opens_the_shape_over_the_clip` | width 1 → 10 000 over 2 s reads 1 at the start and ≈5 000 halfway, at clip time | pass |
| `::a_moving_mask_counts_as_geometry_but_a_fade_does_not` | `moves_geometry` says yes to a mask channel and no to opacity | pass |
| `crates/or_cli/tests/semantic_cli.rs::headless_mask_channels_are_keyframed_and_cleared_by_name` | two keyframes land, a third channel stays empty, `clear-animation --channel mask_width` leaves `mask_centre_x` | pass |
| `apps/or_app/test/clip_animation_mask_channels_test.dart` (4) | no mask ⇒ no channel; a mask ⇒ five; a seeded keyframe carries the clip's own width (5 000) at 2 s and invents no height; two stored keyframes render and one deletes | pass |

Whole-suite results on Debian at this revision: `flutter test --no-pub` 926 passed /
6 skipped (922 before this increment), `flutter analyze --no-pub` "No issues found!",
`dart format` clean. `cargo test -p or_core --lib -- timeline` 98 passed,
`cargo test -p or_app_bridge --lib -- mask` 7 passed.

macOS and Windows are NOT gated at this revision.

## The transferable part

The row said "animated masks" and the honest answer was smaller than the row sounded:
five numbers, not a new animation domain, and the reason the shape could not be one of
them is a property of the keyframe type rather than of the mask. Two mistakes were
available and both were caught by lanes rather than by reading:

- **`--value 0` for a width was refused** with `INVALID_ARGUMENTS`, because the bound
  is 1–20 000 and not 0. A mask of zero width is a mask that shows nothing, and
  `Mask::is_valid` has refused it since it was written; the CLI lane had to use 1.
- **A widget test tapped a button outside its viewport** and the sink stayed empty, so
  the lane looked like a broken panel. `tester.ensureVisible` before the tap fixed it;
  a scrollable panel in a widget lane is not reachable by key alone.

The channels also had to be inert on the NV12 path's neighbours rather than assumed
away: that path is the one place a clip is drawn without a mask, and leaving it
unthreaded would have made two decoders disagree the first time a mask-eligible clip
took it.

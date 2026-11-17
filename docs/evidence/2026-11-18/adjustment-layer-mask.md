# A masked grade graded the whole frame

Priority 2 of the matrix read: "the layer split and the grade work; a mask confining
the grade and an alpha channel in the delivered file do not."

The mask half is now done, and the reason it was missing is one line.

## The defect

`or_render::AdjustmentLayer` had no `mask` field:

```rust
pub struct AdjustmentLayer<'a> {
    pub effects: &'a [EffectReference],
    pub bypassed: u32,
    pub grade: GradeControls<'a>,
    pub opacity: Opacity,
    pub scale: RenderScale,
}
```

The bridge builds that layer from a clip (`crates/or_app_bridge/src/preview.rs`) and
simply did not copy `clip.mask` across. So a person could draw a mask on an
adjustment layer, see it in the inspector, save it — and the grade applied to the
whole frame.

It is not a bug anyone would have reported precisely, because the symptom looks like
"masks do not work on adjustment layers", and the cause is a field that was never
part of the type.

## Why an adjustment mask is not a clip mask

A clip's mask hides *the clip's own pixels*: `layer.a *= mask_coverage(uv, ...)` in
the shader. An adjustment layer has no pixels of its own — that is what
`an_adjustment_layer_grades_the_picture_under_it_and_draws_nothing` asserts — so
"hide its pixels" has no meaning for it. The mask has to say **where the grade
applies** instead, which is what a colour tool's power window means.

So the two implementations differ in where they act, and agree exactly in their
geometry.

## The CPU mirror

The grade runs host-side over composed pixels (`grade_adjustment`), while a clip's
mask is evaluated in WGSL. The same authored shape therefore needs two
implementations, and they have to agree or a person gets a different window on a
grade than on a clip.

`fn mask_coverage_cpu(mask: &Mask, uv_x: f32, uv_y: f32) -> u32` mirrors the
shader's `mask_coverage` step for step:

- rotate the pixel into the shape's own axes (only when the rotation is non-zero, so
  the common case pays no trig);
- normalise by the half size, so one ramp serves a rectangle and an ellipse;
- feather inward from the edge with the same `smoothstep(1 - feather, 1, inside)`;
- invert at the end, as the shader does.

It samples the pixel **centre** (`(x + 0.5) / width`), so a shape edge lands between
pixels on both paths rather than on the CPU hitting corners the GPU does not.

The coverage is then multiplied into the opacity that already existed, so a masked
grade at 50 % is 50 % inside the shape and 0 % outside — one combined factor rather
than two mixes in sequence, which would double-darken a feathered edge.

## The lane, and what it proved

`a_masked_adjustment_layer_grades_only_inside_its_shape` renders a flat 128 grey,
applies a one-stop exposure adjustment with a rectangle over the left half, and
checks three things:

| assertion | why it is needed |
|---|---|
| inside the mask the pixel equals the unmasked grade | the mask must not weaken the grade where it applies |
| outside the mask the pixel is exactly 128 | the defect: this was 255 |
| without a mask the right-hand side is **brighter** | otherwise "outside is untouched" passes because the grade does nothing |

Proven red by restoring the defect — passing `None` instead of the mask:

```
outside the mask the frame must be exactly what it was, got 255
  left: 255
 right: 128
```

## What is still missing from priority 2

- **An alpha channel in the delivered file.** The PNG sequence already writes RGBA,
  but MP4/WebM/MKV do not carry alpha, so a masked grade cannot be delivered as a
  transparent composite. That is an encoder-profile question, not a mask question.
- **A mask UI for adjustment layers specifically.** The inspector's mask controls
  drive `VisualSettings::mask` on clips; whether they are reachable for an
  adjustment layer was not verified by hand in this round, only the render path.
- **Animated masks.** `Mask` is a static shape per clip; there is no keyframe track
  for it.

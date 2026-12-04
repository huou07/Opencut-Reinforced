# Every transformed layer was a triangle

## How it was found

While building a "placement" row (fill / corner / left half / split screen) the
obvious question was whether the numbers a person would type actually land
where their names say. A probe composited one opaque layer at half scale and
printed its footprint on a 40×40 canvas:

```
..........##########....................
..........###########...................
..........############..................
..........#############.................
...
..........##############################
..........##############################
```

A half-scale layer covered `x[10..39] y[0..29] count=690` — 690 pixels of a
400-pixel rectangle, with a staircase down its right side. It reached the frame
edge it should not have touched and left a diagonal wedge out of the corner it
should have filled.

## The cause

Every layer pipeline drew ONE fullscreen triangle:

```wgsl
let positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
);
```

The triangle's hypotenuse runs from `(3, -1)` to `(-1, 3)`, which lies OUTSIDE
the `-1..1` viewport. That is the standard trick for a fragment-everywhere
shader: the clipped remainder covers the whole screen. But the three transform
shaders (`video_blit`, `blend_layer`, `nv12_layer`) do not just project that
triangle — they MOVE its vertices: anchor, scale, rotate, translate. Scaling the
vertices to 50 % pulls the hypotenuse inside the viewport, so the layer's own
geometry is a right triangle whose sloped edge is visible in the picture.

The three vertex shaders are byte-identical on this point, and each drew
`pass.draw(0..3, 0..1)`.

## The fix

Two triangles, six vertices, covering the same square:

```wgsl
let corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, 1.0),
);
```

and `pass.draw(0..6, 0..1)` at all three sites. The transform arithmetic below
the vertex array is unchanged: only the geometry it is applied to.

After: a half-scale layer covers exactly `x[10..29] y[10..29]` — 400 pixels of
400.

## What the probe also established

- **A positive `y_milli_canvas` moves a layer DOWN.** The shader negates the
  stored value, so the number is a screen measurement. This matters because the
  placement presets name corners, and a preset built on the opposite assumption
  puts the picture in the wrong one. `crates/or_render/tests/layer_footprint.rs`
  holds the direction down so the presets cannot drift from it.
- The two halves meet exactly: `leftHalf` covers `x[0..19]`, `rightHalf`
  `x[20..39]`, each 800 of 1 600 pixels.

## Lanes

`crates/or_render/tests/layer_footprint.rs` (three lanes, all on the real
device):

- `a_scaled_layer_covers_a_rectangle_not_a_triangle_when_adapter_is_available`
  — asserts the footprint rectangle AND the pixel count.
- `each_half_layout_covers_its_own_half_when_adapter_is_available` — four
  halves, each edge to edge.
- `a_positive_y_moves_a_layer_down_the_frame_when_adapter_is_available`.

**Proven red** by restoring the triangle:

```
a half-scale layer must sit in the middle half, not run to an edge
  left: (10, 39, 0, 29)
 right: (10, 29, 10, 29)
the left half must cover exactly its half of the frame
  left: (0, 39, 0, 39)
 right: (0, 19, 0, 39)
```

## What this touches, and what it does not

Every scaled, rotated, corner-placed or masked layer went through one of these
three shaders, so the wedge was present in the preview, in every delivered file
and in every golden still. It is now gone; no golden still in the tree had been
compared against a scaled layer, which is why none of them moved.

Not fixed here: the shape of the LAYER is a quad, but there is still no corner
pin (a quad whose four corners move independently), and no perspective.

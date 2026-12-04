# Masks: confining a layer to part of the frame

Date: 2026-11-15. Revision: `9ca907ab` + this change set. Host: macOS M5.

## What was missing

A clip could be moved, scaled, cropped and blended, but it could not be *shaped*.
There was no way to keep a layer inside a third of the frame, cut a hole through
the middle of a picture, or feather an edge. That made the compositing story
half-finished: blend modes say how two pictures combine, and a mask says where
the top one exists at all.

`grep -c "mask\|Mask" crates/or_core/src/timeline.rs` returned 0 before this
change.

## What changed

**State.** `or_core::MaskShape` is `Rectangle` or `Ellipse`, and `Mask` holds a
centre and size **in basis points of the layer's own size**, a rotation, a
feather and an inversion flag. `VisualSettings::mask` is an `Option`, omitted
from the file when absent, so existing projects open and composite unchanged.

The geometry is deliberately in the layer's space, not the canvas's: a mask is a
property of the picture, so moving, scaling or rotating the clip carries it
along. Width and height may exceed 10 000 basis points so a mask can be larger
than the layer and slide across it — a slow reveal is one mask plus keyframes
rather than a new shape per frame.

**Compositing.** All three fragment stages — the RGBA blit, the NV12 layer and
the blend shader — gained one `mask_coverage` function. It returns a coverage in
`0..1` from the fragment's own source UV, using a normalised distance that is
exactly 1.0 at the edge of both shapes, so one feather ramp serves a rectangle
and an ellipse alike. A shape code of `0` means no mask and returns full coverage,
which is why an absent mask needs no bind group.

**The shortcuts, again.** The direct paths still returned a source frame whole.
A masked clip now refuses them, exactly as a blended one does, because hiding part
of a frame is not something a copy can do.

**Surface.** `timeline set-clip-visual --mask rectangle|ellipse|none` plus
`--mask-centre-x`, `--mask-centre-y`, `--mask-width`, `--mask-height`,
`--mask-rotation`, `--mask-feather` and `--mask-inverted`; the bridge carries the
shape code and the geometry plus an `update_mask` flag; the inspector shows a
None/Rectangle/Ellipse row, the geometry boxes only when a mask exists, and an
Invert switch.

## How it was verified

**On real pixels** (`crates/or_render/tests/masks.rs`, six lanes): each composites
a red layer over a blue base and reads the pixel back at chosen points. Proven red
by making every shader ignore the mask:

```
a_default_mask_hides_nothing           ok
a_rectangle_half_hides_the_other_half  FAILED
an_ellipse_is_round                    FAILED
an_inverted_mask_cuts_a_hole           FAILED
a_feather_makes_the_edge_a_gradient     FAILED
a_rotated_rectangle_turns_its_edges    FAILED
```

The one that still passed is the identity case, which is exactly right: a mask
that hides nothing is indistinguishable from no mask.

**Through the real export pipeline.** A 1280×720 project with one clip carrying
`--mask ellipse --mask-width 5000 --mask-feather 1000`, exported as FFV1+PCM mkv
and sampled on the frame:

| Position | Before the shortcut fix | After |
|---|---|---|
| centre | 29 | 29 |
| left edge, x = 2 | 76 (the picture) | 0 |
| x = 200, inside the ellipse | 76 | 29 |
| x = 500, outside the 0.25-wide ellipse | 225 | 225 |
| top centre | 29 | 0 |

Before the fix the mask was applied *nowhere*: the clip took the covering fast
path, which returns the decoded frame and never consults a mask. After it, the
picture appears only inside the ellipse and the rest is the clear colour.

**GUI journey** `scripts/ui_scenarios/mask-shape.json`: new project, import,
insert, pick Ellipse, apply, save. PASS on macOS, and the saved project holds
`{"shape": "ellipse", …}`. The journey also asserts that the Invert switch is
absent before a mask exists, so the panel does not offer geometry for a shape
that is not there.

## What is not done

Polygon and bezier paths, matte tracking, mask expansion/contraction and
keyframed masks are separate rows in the capability matrix. Chroma key is the
next compositing primitive after this one, and it needs a per-pixel matte rather
than a shape, so it will not reuse this geometry — only the coverage contract.

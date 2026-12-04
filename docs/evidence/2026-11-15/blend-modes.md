# Blend modes: from a name in a list to pixels in the file

Date: 2026-11-15. Revision: `7183651c` + this change set. Host: macOS M5.

## What was missing

The product had no way to say how a layer composites over the picture already in
the frame. `VisualSettings` carried transform, crop, opacity, animation, four
effects and two transitions — nothing about compositing. Every layer therefore
composited `Normal`, which is correct for one covering layer and useless for a
picture-in-picture stack, a multiply grade or a screen glow.

The capability matrix called this the second priority after a typed effect graph,
because almost every other compositing feature builds on it: an adjustment layer
is a blend mode plus a scope, a chroma key is a blend mode plus a matte, and a
mask is what decides the alpha that the mode mixes by.

## What changed

**State.** `or_core::BlendMode` is a closed typed set with a stable wire name and
a compositor code:

| Wire name | Code | Formula (per channel, straight alpha) |
|---|---|---|
| `normal` | 0 | `s` |
| `multiply` | 1 | `b·s` |
| `screen` | 2 | `b + s − b·s` |
| `overlay` | 3 | `b ≤ 0.5 ? 2bs : 1 − 2(1−b)(1−s)` |
| `add` | 4 | `min(b + s, 1)` |
| `darken` | 5 | `min(b, s)` |
| `lighten` | 6 | `max(b, s)` |
| `difference` | 7 | `|b − s|` |
| `hard_light` | 8 | `s ≤ 0.5 ? 2bs : b + (2s−1) − b(2s−1)` |
| `soft_light` | 9 | W3C: `b − (1−2s)b(1−b)` below, `b + (2s−1)(D−b)` above |

`VisualSettings::blend` defaults to `Normal` and is skipped when it holds it, so
every existing project keeps its exact bytes and no migration is needed.

**Compositing.** The renderer gained a second pipeline. A `Normal` stack draws
straight into the target with hardware alpha blending and is unchanged. A stack
that names any other mode accumulates in a pooled target; before each blended
layer the accumulation is copied into a scratch target that the shader binds as
the backdrop, and the destination loads so pixels the layer does not cover
survive. That pass runs with hardware blending **off** because the shader does
the source-over itself.

**The shortcuts had to learn about it.** Two paths in `or_app_bridge` returned a
source frame untouched: the covering-clip fast path, and the NV12 layer path
whose shader has no backdrop binding. Both now refuse a layer that names a mode.
This was not theoretical — the first end-to-end measurement showed
`multiply` moving a 128-step luma frame by 4 steps instead of 48, because the
layer was being composited by the YUV shader as `Normal`.

**Surface.** `timeline set-clip-visual --blend MODE` on the CLI (with `none` as
the identity), `blend_kind`/`update_blend` on the bridge view, and a chip row in
the inspector under OPACITY.

## How it was verified

**Arithmetic on real pixels** (`crates/or_render/tests/blend_modes.rs`, ten
lanes): each mode composites two flat layers on the device and the centre pixel
is compared with the formula within one 8-bit step. Proven red by forcing the
stack through the `Normal` path:
`multiply channel 0: expected [64, 128, 0, 255], got [128, 128, 255, 255]`.

**Parity** (`crates/or_render/tests/preview_export_parity.rs::a_blended_layer_is_the_same_picture_in_both_output_layouts`):
all ten modes through both the RGBA readback the viewer gets and the NV12
readback an export gets, PSNR ≥ 30 dB, plus the composed pixel against the
formula computed in the test.

**Through the real export pipeline** — a 64×64 two-image project (base
`rgb(128,200,60)`, top `rgb(200,100,128)`, top layer `multiply`) exported as
FFV1+PCM mkv and decoded back:

```
measured   (100, 79, 30)
expected   (100, 78, 30)   [b·s/255 per channel]
```

The one-step gap is the RGB→YUV→RGB round trip, not the blend.

**The defect that measurement caught** — the same two-layer stack of a real video
fixture, exported as MP4, frame 20, mean luma:

| Top layer | Before forcing RGBA | After |
|---|---|---|
| `normal` | 127.77 | 127.77 |
| `multiply` | 123.32 | 121.36 … and per-pixel arithmetic now matches |

The 4-step difference was the YUV path silently dropping the mode. The final
check compares every pixel of the control export against the arithmetic of the
multiply export rather than a mean, because a mean hides a wrong picture that
happens to average out.

## What is not done

Masks, chroma key, adjustment layers and a blend-mode picker in the Viewer are
separate work items in the capability matrix. This change gives them the
compositing primitive they all need. `SoftLight` and `HardLight` are new modes
with no presets or thumbnails in the UI yet, and the inspector shows the mode as
a chip row rather than with a live preview swatch.

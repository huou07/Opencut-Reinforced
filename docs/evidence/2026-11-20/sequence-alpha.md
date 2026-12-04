# A PNG sequence with an alpha channel that is actually transparent

**Date:** 2026-11-20
**Revision:** `a58f5a70` onward, this commit
**Host:** macOS M5 (10 cores)

## The claim that was false

The export dialog's image-sequence tile says: *"One numbered PNG per frame, with
alpha. For a compositor or a grade."* The matrix row said `pix_fmt=rgba`, IHDR
colour type 6. Both are true about the **container** and both were false about
the **picture**: every frame of every sequence this build ever wrote was fully
opaque.

Measured on a real text project (`/tmp/alpha/a.orproj`, one 3 s text clip on an
otherwise empty 640x360 canvas, exported with
`OR_PROJECT_BENCH_PROFILE=png OR_PROJECT_BENCH_FRAMES=2`):

```
png 640 360 colortype 6 alpha values [255] distinct 1
```

One alpha value across all 230 400 pixels. The same frame read back through
`ffmpeg` from an FFV1/MKV export of the same project: `alpha samples [255]`.
The alpha channel existed and carried nothing.

## Why

`RenderDevice::compose_into` began every frame with

```rust
load: wgpu::LoadOp::Clear(SyntheticColor::BLACK.wgpu())
```

and `SyntheticColor::BLACK` is `[0, 0, 0, 255]`. That is right for a delivery:
every pixel of a finished picture is a pixel, and a codec that does not store
alpha must not be handed a hole. It is exactly wrong for a matte pass — the one
format whose purpose is to be laid over something could not be.

The clear colour was not a parameter anywhere. `composite_layers`,
`composite_segmented`, `compose_segment`, `compose_into`, `draw_normal_run` and
`blit_into` all took the black one implicitly, so the export path had no way to
ask for a different frame even though `RenderOutput::Packed` travels through the
same code as the viewer.

## The fix

1. **The background is an argument.** `composite_layers_on(size, layers,
   background)` and `composite_segmented_on` / `compose_into_on` carry it down;
   `composite_layers` and `compose_into` keep their signatures and pass
   `SyntheticColor::BLACK`, so no existing caller moved.
2. **`SyntheticColor::TRANSPARENT`** is `[0, 0, 0, 0]`, declared beside `BLACK`
   and `GREEN` with the difference stated: *absent* versus *black*.
3. **The alpha is divided back out.** Hardware alpha blending accumulates
   premultiplied, so a 60 %-covered red glyph arrives as `(120, 24, 24, 153)`.
   `composite_layers_on` runs `un_premultiply_in_place` when the background is
   not opaque — the same helper the effect pipeline already uses, not a second
   implementation. Alpha is untouched, so a frame with a transparent background
   is straight-alpha RGBA, which is what a PNG writer stores.
4. **`export_png_sequence` asks for the transparent background.** Every other
   export goes through `render_with_size`, which delegates to
   `render_with_background(..., SyntheticColor::BLACK, ...)`.

Measured on the same project after the fix:

```
png 640 360 colortype 6 alpha buckets 236
most common alpha values [(0, 227260), (255, 2146), (80, 95), (208, 71), (144, 47), (16, 39)]
fully transparent px 227260 opaque px 2146
```

227 260 pixels absent, 2 146 opaque (the glyph body), and 233 intermediate
values along the glyph's anti-aliased edges — a real matte, not a hard cut.

## The lanes, and what they are worth

`crates/or_render/tests/composite_background.rs` — five lanes on the renderer
itself:

| lane | what it holds |
|---|---|
| `an_empty_stack_on_a_transparent_background_is_nothing_at_all` | a frame with nothing drawn has no opaque pixel |
| `an_empty_stack_on_black_is_still_an_opaque_frame` | the default did not move |
| `the_pixels_a_layer_does_not_cover_stay_transparent` | outside a mask alpha 0, inside 255 |
| `a_transparent_frame_still_carries_the_colour_the_layer_drew` | the un-premultiply, on a feathered edge |
| `an_opaque_background_is_drawn_under_the_layers` | a stated background is what shows through |

`crates/or_app_bridge/src/preview.rs`,
`mod png_sequence_alpha_tests::a_png_sequence_keeps_the_alpha_of_the_pixels_nothing_covered`
— the lane that would have caught the original defect: it runs a **real**
sequence export of one letter and decodes `frame_000001.png` back with the same
`png` crate and pin the writer uses. It asserts that most of the frame is absent,
that the glyph is opaque, and that neither of those is all of it (an 0/255-only
frame has lost the anti-aliasing a small glyph needs to read).

Both proven red:

- putting the sequence back on `SyntheticColor::BLACK` →
  `a letter on an empty frame covers a small part of it, so most pixels must be
  absent rather than black`;
- skipping `un_premultiply_in_place` →
  `a 60 %-covered red pixel must still be red, not a darker red: [63, 13, 13, 81]`
  (the premultiplied value of a 200-level red at 60 % coverage is 120; reading 63
  is that value divided by alpha twice).

The five render lanes were green *before* the bridge lane existed, and so was
the exported-file test in the sequence slice — because neither had ever asked
what the alpha channel contained. That is the same shape as the earlier
`ASSET_LICENCE` and "no dialog entry" defects: a surface described by its
container, not by its content.

## What this is not

- **Not alpha in a delivered container.** MP4/H.264, WebM/VP9 and FFV1/MKV still
  write opaque frames; only the PNG sequence and the packed readback carry
  transparency. `docs/reference/capability-matrix.md` priority 2 still lists an
  alpha channel in the delivered containers as open.
- **Not a background colour control.** The GUI offers a sequence; it does not yet
  offer "compose over this colour" for anything else.
- **No premultiplied output option.** A compositor that wants premultiplied
  frames gets straight alpha and must multiply itself.
- **Not fixed for the viewer.** The viewer keeps the opaque background, which is
  correct: a picture for a person is opaque.

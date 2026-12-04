# A blur that pays only for its blur

Date: 2026-11-29

Host: `debian` (i5-13500T, 20 threads, 15 GB, Debian 13, Intel UHD 770).

Increment: the CPU half of capability-matrix row 175 that is still open. The
neighbourhood effects (blurs, glow, clarity, sharpen, grain, VHS, transitions)
remain CPU work by design — the device path shipped in `c7c72764` covers
colour arithmetic only. This increment does not move them to the device; it stops
them paying for work that is not the blur.

## The defect

Every blur-class effect wraps its two separable passes in a premultiply pair,
because averaging straight-alpha colour is the wrong average: a transparent pixel
carries RGB 0 and drags the result toward black.

`clarity_pixels` has banded that pair since the measurement that justified it
(3.26 ms + 6.05 ms serial against 8.8 ms for the two banded blurs together).
The five OTHER effects that carry a pair were still calling the serial versions:

| Effect | Site |
|---|---|
| gaussian blur | `EffectReference::GaussianBlur` arm, `premultiply_in_place(&mut output)` |
| motion blur | `EffectReference::MotionBlur` arm |
| spin blur | `EffectReference::SpinBlur` arm |
| zoom blur | `EffectReference::ZoomBlur` arm |
| sharpen | `EffectReference::Sharpen` arm, on its copy of the original |

So one frame paid for one policy in one effect and the opposite policy in five
others, and which one you got depended on which slider you moved.

## Why every lane was green

`premultiply_in_place` starts with

```rust
if alpha == u8::MAX as u32 { continue; }
```

An opaque pixel costs a comparison. Every fixture in the suite was opaque, so the
serial pair was free in every test and expensive only in the product: titles,
badges, overlays, motion scenes and every matte export carry real partial alpha.
This is the same shape of blindness as the frame-versus-layout lane in `9e3539d3` —
the test built the frame the code wanted, not the frame a person exports.

The measurement lane was extended with `alpha_gaussian_8000` and
`alpha_clarity_8000` rows over a real partial-alpha ramp, so the pair is now
visible in the numbers at all.

## The change

Two helpers beside the serial originals, so the pair is read together:

```rust
fn premultiply_banded(pixels: &mut [u8], width: usize, height: usize) {
    let bands = blur_band_count(width, height, true);
    for_each_row_band(pixels, width, bands, premultiply_in_place);
}

fn un_premultiply_banded(pixels: &mut [u8], width: usize, height: usize) {
    let bands = blur_band_count(width, height, true);
    for_each_row_band(pixels, width, bands, un_premultiply_in_place);
}
```

The symmetry is the point and is why they sit next to each other: whatever banding
the premultiply took, the un-premultiply must take, or a frame is prepared in one
band layout and finished in another.

## Measured

`cargo test --release -p or_render --test blur_cost -- --ignored --nocapture`,
1920×1080, 20 runs each. Medians on this host move by a millisecond or two between
runs, so the MINIMUM is quoted — it is the figure that repeated.

| Row | before (median / min) | after (median / min) |
|---|---|---|
| `gaussian_8000` (opaque) | 8.99 / 8.40 | 8.31 / 7.44 |
| `alpha_gaussian_8000` | **15.07 / 13.53** | **10.94–12.36 / 10.28–10.72** |
| `alpha_clarity_8000` | 22.44 / 17.89 | 17.61–18.51 / 13.15 |

Read it as: an opaque 8 px gaussian and a partial-alpha one now cost almost the
same, where the alpha frame used to cost about 5 ms more for the same picture. The
wrapper stopped being visible.

## Lanes

| Claim | Lane | Proven red by |
|---|---|---|
| a partial-alpha stack drawn through the banded pair is byte-identical to the serial pair | `crates/or_render/src/lib.rs::a_blurred_partial_alpha_frame_is_the_picture_the_serial_pair_draws` | making `premultiply_banded` a no-op → `changed 18390 bytes of a partial-alpha blur` |
| banding alone changes no byte | `crates/or_render/src/lib.rs::a_banded_premultiply_pair_is_the_same_picture_as_a_serial_one` (pre-existing) | — |
| the pair is MEASURED on a frame that has alpha | `crates/or_render/tests/blur_cost.rs` `alpha_*` rows | before this change the lane had no row where the pair existed |

## A sabotage that did NOT go red, and why that is honest

Adding one to a single output byte inside `premultiply_banded` left the lane green:
the blur that follows spreads that byte over its whole kernel, and the
un-premultiply rounds it away. That is a property of the picture, not a hole in the
lane — the lane compares the FINAL frame, which is what a person sees. The no-op
sabotage above is the one that proves the lane reaches the pair at all.

## What is still NOT claimed

- The neighbourhood effects are still CPU. Row 175 stays **PARTIAL**: moving a blur
  to the device needs the picture to already be a texture, which is the same
  argument `docs/adr/0021-a-grade-drawn-on-the-device.md` makes for the grade.
- `clarity` is still the most expensive single effect in the stack (13–18 ms at
  1080p). It runs two blur passes plus a local-contrast pass; only the wrapper moved.

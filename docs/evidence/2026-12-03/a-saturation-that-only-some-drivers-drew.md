# A saturation that only some drivers drew

**Date:** 2026-12-03

## What CI said

`gpu_grade_identity`, two lanes, on the software Vulkan device that made the render lanes
runnable at all:

```
every_pointwise_kind_draws_the_same_bytes_as_the_cpu_pipeline:
  Saturation { amount_milli: 900 } differed in 3 bytes, worst 1
a_boundary_the_shader_cannot_draw_splits_the_run: (same shape)
```

Three bytes, one code value. On this host's Intel UHD 770 the same twelve lanes pass.

## The cause, and why this is the SECOND time

The WGSL backend for saturation wrote

```wgsl
let luma = c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722;
round_half_away(clamp255(luma + (c.r - luma) * row.x))
```

Two expressions a driver may **contract**: `luma + (v - luma) * gain` is a multiply and an
add, and the dot product is two more. A contracting driver computes a fused value; a
non-contracting one computes two roundings. Where the result lands on .5 the two differ by
one code value.

This is the same defect `contrast` carried until 2026-11-29 (`(c - 128) * gain + 128`, found
at `v = 13, gain = 1.1`: fused 1.4999972 against unfused exactly 1.5). It was fixed by
naming `fma`, and the fix was not applied to the two other kinds that have the same shape —
`saturation` and `vibrance`. `vibrance` has not failed yet; it is the same expression and is
fixed here rather than waiting for a driver to say so.

## The fix

Both sides NAME the operation:

| | before | after |
|---|---|---|
| WGSL saturation | `luma + (c - luma) * gain` | `fma(c - luma, gain, luma)` |
| WGSL vibrance | same shape | `fma(c - luma, factor, luma)` |
| WGSL luma | `c.r*0.2126 + c.g*0.7152 + c.b*0.0722` inline | `bt709_luma_here(c)` = a `dot` |
| host saturation | `luma + (v - luma) * factor` | `(v - luma).mul_add(factor, luma)` |
| host vibrance | same shape | same |
| host luma | inline | `bt709_luma(red, green, blue)` |

`fma`/`mul_add` are correctly rounded by IEEE-754, so both sides compute the same exact
value and then round once. That makes them equal **by construction**, not by two
implementations happening to agree.

## Verified on BOTH devices

The failure only exists on one driver, so a fix tested on one driver proves nothing:

```
VK_ICD_FILENAMES=…/lvp_icd.json cargo test -p or_render   → 348 passed, 0 failed
cargo test -p or_render                                    → 348 passed, 0 failed
```

including all twelve `gpu_grade_identity` lanes, and the whole workspace 2361 / 0 with
clippy clean.

## Not claimed

That the two other kinds with a dot product are now safe in every respect — `hue_rotate`
computes a 3×3 product where every term is a multiply and an add, and it is held to byte
identity by the same lanes, which pass on both devices today. A driver that contracts
differently could still separate them; the durable rule is the one written down for
contrast, and it now covers three kinds rather than one.


## The byte that survived the first fix

After naming `fma` around the outer expression, CI still failed:

```
Saturation { amount_milli: 900 } differed in 1 bytes, worst 1
```

Three bytes became one, which is the shape of a remaining FREEDOM rather than a wrong
formula. It was `dot`: the WGSL specification does not fix the order `dot` multiplies and
adds in, and a driver may fuse its terms differently from the host's plain sum. Naming the
outer `fma` did not constrain the inner product.

So the luma became an explicitly NESTED `fma` chain on both sides:

```
WGSL   fma(rgb.r, 0.2126, fma(rgb.g, 0.7152, rgb.b * 0.0722))
host   red.mul_add(0.2126, green.mul_add(0.7152, blue * 0.0722))
```

and `hue_rotate`'s 3x3 product got the same treatment (`row[0].mul_add(x, row[1].mul_add(y,
row[2] * z))`) even though no lane has failed there yet — it is the same expression shape
and the same freedom.

**The lesson worth keeping:** "name the operation" is not one edit. A named multiply-add
around an unnamed sum leaves the sum free, and a lane that reports 3 differing bytes and
then 1 is telling you it found two freedoms in the same line, not that it is flaky.

Verified again on both devices after the second fix: 12 identity lanes green, `or_render`
348 passed with the software ICD and with the hardware device, workspace 2361 / 0, clippy
clean.

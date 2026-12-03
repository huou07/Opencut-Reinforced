# A gain stage that had two answers

**Date:** 2026-12-03

## The sequence, because the first two attempts were wrong

`gpu_grade_identity` compares the CPU effect pipeline against the shader byte for byte. CI
failed it on the software Vulkan adapter:

```
Saturation { amount_milli: 900 } differed in 3 bytes, worst 1
```

1. **Named `fma` on both sides.** The expression was `luma + (v - luma) * gain`, which a
   driver may contract. After the fix CI reported **1 byte, worst 1** — better, not gone.
2. **Named the dot product too** (`dot` does not fix its summation order). Still
   **1 byte**. Two guesses, each reducing the count by two thirds and stopping.
3. **Stopped guessing and made the lane print the texel.** The new `first_differences`
   helper reports the coordinate, the channel and both values:

   ```
   pixel (195, 76) red: host 185, device 186
   ```

   (195, 76) in that fixture is `(195, 76, 58)`. Its luma is 99.9998, and the red channel
   lands on 185.4999 — one ten-thousandth below the .5 boundary. Any reassociation of the
   luma moves it across.

## Why no expression fixes it

`fma(a, b, c)` is correctly rounded **for one operation**. The freedom is not inside the
fma; it is in *which* operations there are. A driver without the instruction implements
`fma` as a multiply and an add, and a driver with it implements one fused op. Measured: a
single texel disagrees in 1 of 16 777 216, which is exactly the shape of the failure.

The three numbers that decided the fix:

| form | channels differing from the shipped float image |
|---|---|
| integer luma, float gain stage | 33 663 590 of 352 321 536 (9.6 %) |
| **integers throughout** | **3 634 755 (1.03 %), worst 1 code value** |
| float luma rounded to a byte | 4.98 % |

## The fix

`saturation` and `vibrance` are now defined in **integers**, in the parameter's own units:
`gain_milli` is thousandths, the luma keeps sixteen fractional bits, and one division with
a rounding constant does the only rounding. The shader reduces the luma to ten fractional
bits first (a raw sixteen-bit luma times 1000 overflows its `i32`) and the host does the
same, so the two compute one identical integer.

Verified byte-identical on **both** devices this host can present:

```
force_fallback_adapter=true   (lavapipe)  12 lanes passed
the Intel UHD 770                         12 lanes passed
workspace                                 2362 passed, 0 failed
```

## What this costs, stated plainly

The shipped image changes. `a_banded_pointwise_run_draws_the_frame_the_serial_run_drew`
pinned the hash of a five-effect stack and it moved
(`0x341C_3AE5_34E2_689D` → `0xB6EE_43E8_5892_6B35`). 1.03 % of channels move by one code
value. That is a **product decision**, taken because the alternative is a picture that
depends on which GPU a person happens to own — and the difference is invisible (one code
value) whereas the nondeterminism is not: it is what made a byte-identity lane fail on one
driver and pass on another for a month.

## Not claimed

- `hue_rotate` still multiplies floats (a 3×3 product). It is byte-identical on both
  devices today and is NOT covered by this reasoning.
- Nothing was changed for contrast, exposure, temperature or tint: their expressions are a
  single multiply or a single `fma`, which is correctly rounded by definition.
- The instrument that found this (`first_differences`) is the durable part. Two rounds of
  fixing went to the wrong place because the failure said "3 bytes" and nothing else.

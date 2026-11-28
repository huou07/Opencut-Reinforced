# 21. A pointwise grade is drawn on the device, and the backdrop stays there

Status: accepted, 2026-11-28.

## The problem

An adjustment layer grades the picture under it. The shipped implementation
composited that picture into a pooled target, read it back to the host, ran the
same effect pipeline an exported frame takes, and uploaded the graded bytes to
compose the rest of the stack over them. Correct, and measured at 1920×1080 in
release on the Debian host's UHD 770: **21.39 ms per adjustment layer per frame**,
of which the grade itself was **0.47 ms** and the rest was the round trip.

The round trip is not an artefact of the shape being written badly. It is what the
shape costs: a readback is a full-frame copy out of GPU-visible memory and an
upload is the same copy back, and no amount of work on the arithmetic removes
either.

## The decision

A boundary whose every live effect is colour arithmetic — one of the nine
pointwise kinds (`is_pointwise`: Brightness, Contrast, Saturation, Exposure,
Temperature, Tint, Vibrance, HueRotate, Posterize) with a neutral mask, full
opacity and no wheels, curves or lookup table — is graded by a fragment shader
between two pooled targets. The accumulated picture never leaves the device.

Two consequences follow, and both matter more than the shader's own speed:

* **The frame does not come back.** `composite_layers` still reads the finished
  picture once, because that is its contract, but the segmented path adds no
  readback of its own. An export to NV12 does not read the graded picture back as
  RGBA at all: the conversion runs on the device exactly as it does for a stack
  with no boundary, and `composite_layers_nv12_pending` — which used to REFUSE an
  adjustment layer with `AdjustmentLayerNv12Unsupported` — now pipelines it.
* **A stack that ends on a boundary skips the trailing blit.** That is the common
  shape (an adjustment layer dropped on the top of the stack) and the blit is
  0.4–0.6 ms a frame, more than the grade.

Measured with `cargo test --release -p or_render --test adjustment_cost --
--ignored --nocapture`: a three-effect grade costs **4.73 ms** on the device where
the host shape cost **47.36 ms** on the same frame, and once the trailing blit is
skipped the device delta over a plain 1080p stack is inside the noise (the lane
printed −2.24 ms, which is a measurement, not a win).

## Why identity is structural rather than tested-into

A faster grade that is a DIFFERENT grade is not an optimisation. This project
already demands byte-identical banded and fused passes (AC25, AC31, AC53), and a
GPU path that moved one code value would need its own tolerance rule, which would
then be a second definition of what a grade is.

So the shader does no derivation of its own. Every scalar is computed in Rust by
the same expression `pointwise_pass` uses, and the shader only adds, multiplies,
rounds and clamps:

* `2^stops` is computed in Rust, because WGSL's `powf` is one ULP from Rust's and a
  probe that let the shader call it diverged in **44 of 16 384 bytes**;
* the nine hue-rotation weights are computed in Rust for the same reason (`sin` and
  `cos` are not bit-equal across the boundary);
* rounding is `floor(x + 0.5)`, because WGSL's `round` rounds half to EVEN while
  Rust's `round` rounds half AWAY FROM ZERO — proven red: replacing it with `round`
  made contrast differ in 3 840 bytes.

Proven over the whole domain rather than by sampling: a 256×256 ramp holds every
code value in every channel, and all nine kinds answer zero differing bytes alone
and in a nine-effect stack (`crates/or_render/tests/gpu_grade_identity.rs`).

## What falls back, and why it falls back whole

A boundary with a blur, a glow, a mask, a wheel, a curve or a lookup table keeps
the host shape. Not because drawing those would be slower, but because drawing
part of a grade on the device and part on the host would be two implementations of
one picture inside a single frame — exactly the drift the identity lanes exist to
prevent.

The refusal is per STACK, not per boundary: one undrawable boundary sends the whole
stack down the host path, including the boundaries that could have been drawn. A
mixed frame would need the CPU and device results to agree across a texture
boundary, and there is no way to prove that beyond the arrangement that already
does (one implementation of each).

## Rejected alternatives

* **Grade on the device but let the shader call `pow`, `sin` and `cos`.** Faster to
  write, and it changes the picture. The whole point of a grade is that the same
  numbers drawn twice are the same picture.
* **A compute pass writing the graded signature into the effect uniform instead of
  three rows per effect.** The rows are what make the shader a table lookup; a
  compute prepass would need a second buffer, a second bind group and a dispatch to
  save arithmetic that is already 0.6 % of the frame.
* **Draw the boundary into the SAME target it reads (ping-pong inside one pass).** A
  render pass cannot sample its own attachment. Two pooled targets already cost
  nothing per boundary after the first frame.
* **Keep the host path and optimise the readback instead.** There is nothing to
  optimise: it is a copy of 8.3 MB each way at 1080p. The measurement that named
  the shape (0.47 ms of work against 21.39 ms of transfer) says the transfer is the
  whole cost.
* **Accept a tolerance and blend the two paths per boundary.** A tolerance is a
  second definition of a grade. A project that ships looks people compare across
  builds cannot have one.

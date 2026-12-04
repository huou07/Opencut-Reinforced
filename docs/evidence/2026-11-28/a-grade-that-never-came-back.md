# A grade that never came back

Date: 2026-11-28. Commit: the one this page ships with. Host: `debian`, i5-13500T,
UHD 770 (Mesa 25.0.7, Vulkan), 20 threads.

## What was wrong

An adjustment layer cost **21.39 ms per frame at 1920×1080**. The grade itself was
**0.47 ms**. The other ~21 ms was one readback of 8.3 MB and one upload of the same
bytes, because the shipped shape composited the backdrop into a target, copied it to
the host, graded it in Rust, and uploaded it again to draw the rest of the stack.

That number is measured, not assumed:
`cargo test --release -p or_render --test adjustment_cost -- --ignored --nocapture`
printed, before the change:

```
adjustment_cost: a bare 1080p grade over pixels costs 0.47 ms; one layer's upload-plus-composite-plus-readback costs 15.41 ms
adjustment_cost: 1920x1080 plain 19.17 ms, cpu backdrop 40.57 ms, delta 21.39 ms per adjustment layer per frame
```

## What was done

A boundary whose live effects are all colour arithmetic is graded by a fragment
shader between two pooled targets. See ADR 0021 for the decision and the rejected
alternatives.

The identity claim was settled BEFORE the shape was built, with a probe lane that
compared a WGSL reimplementation against `pointwise_pass` over a 256×256 ramp that
holds every code value. It found two real divergences:

* exposure differed in **44 of 16 384 bytes (worst 1)**, because WGSL's `powf` is one
  ULP from Rust's. Fixed by computing `2^stops` in Rust and passing the factor;
* the same for hue rotation's `sin`/`cos`, fixed by passing the nine weights.

And one that a test would never have found by sampling: WGSL's `round` rounds half
to EVEN while Rust's rounds half AWAY FROM ZERO. The shader must write
`floor(x + 0.5)`. Proven red by changing it back: contrast then differed in 3 840
bytes.

## What it measures now

```
adjustment_cost: one 1080p layer 15.41 ms; a three-effect grade on the device 13.18 ms (delta -2.24); the same grade through the host 59.68 ms (delta 44.26)
```

Read the two shapes against each other rather than against the plain row: the host
shape's **+44.26 ms** and the device shape's **−2.24 ms** are the same grade on the
same frame in the same build. The negative delta is not a win over doing nothing —
it is the trailing blit that a stack ending on a boundary no longer pays, and it is
inside this machine's run-to-run noise. The honest claim is that a drawable grade
costs **one full-frame pass**, where the host shape cost a pass plus two transfers.

## How it is held

`crates/or_render/tests/gpu_grade_identity.rs`, nine lanes:

| Lane | Claim | Proven red by |
|---|---|---|
| `every_pointwise_kind_draws_the_same_bytes_as_the_cpu_pipeline` | all nine kinds, over every code value | `floor(x + 0.5)` → `round`: contrast differed in 3 840 bytes |
| `a_mixed_stack_draws_the_same_bytes_as_the_cpu_pipeline` | nine effects in an order where each sees the previous one's result | the same sabotage: 145 bytes, worst 32 |
| `a_neutral_stack_changes_nothing` | a grade of identity values is not a rewrite | — |
| `a_stack_the_shader_cannot_draw_falls_back_to_the_cpu` | a blur sends the whole stack to the host | — |
| `a_bypassed_effect_is_not_drawn` | the bypass mask is read on both paths | — |
| `a_drawable_grade_really_is_drawn_on_the_device` | the device path is a path, not dead code | forcing the host route: `a drawable grade did not reach the device pass` |
| `an_export_of_a_drawable_grade_converts_on_the_device` | NV12 export of a graded stack equals the reference conversion | — |
| `an_export_of_an_undrawable_grade_still_takes_the_host_route` | the fallback still exports the same planes | — |
| `a_pending_export_pipelines_a_drawable_grade` | a queued export that used to refuse now queues | — |

The last three exist because the export path used to REFUSE an adjustment layer
outright (`AdjustmentLayerNv12Unsupported`), since a host grade cannot be converted
before it has come back. A device grade is already a texture, so the conversion runs
where it always did.

## What is still not claimed

Neighbourhood work — blurs, glows, clarity, sharpening — still runs on the host. It
has no coefficient form and would need a second shader shape (a separable pass, or a
compute dispatch) rather than a table. The row that names this is
`docs/reference/capability-matrix.md` line 175, and it moves from MISSING to PARTIAL
for exactly that reason: the effect PATH is on the device now, the whole effect
library is not.

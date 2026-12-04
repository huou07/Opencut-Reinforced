# A run of boundaries is one pass

Date: 2026-11-29

Host: `debian` (Intel UHD 770, Vulkan, Mesa 25.0.7), 1920×1080 release build.

Increment: row 177's fuse half, for the one case where fusing is provably exact.

## Why this fuses and a pair of layers does not

Row 177 refused "fuse" on a structural ground: a render pass cannot sample its own
attachment, so two LAYERS that blend cannot be merged into one pass. Adjustment
boundaries are a different case, and the difference is what the increment turns on:

> An adjustment layer is not a picture, it is a boundary. Two adjacent boundaries have
> nothing between them, so the second one grades exactly the picture the first one
> produced — and every pointwise effect is a function of a SINGLE pixel, so a run of them
> is a run of single-pixel functions. Composing those functions is exact, because the
> second pass would read nothing the first one wrote to a neighbour: it does not read
> neighbours at all.

So four adjacent pointwise boundaries were four full-frame device passes and are now one.

## What was built

`fn fused_run(layers, first) -> Option<(usize, Vec<EffectReference>, u32)>` in
`crates/or_render/src/lib.rs` — walks forward from a boundary while every boundary it
meets is drawable by the grade shader, unions their LIVE effects (bypassed and
identity-valued entries dropped, exactly as `grade_uniform` drops them), and stops at
`MAX_GRADE_EFFECTS`. `composite_segmented_graded` now steps by the returned run length
instead of by one, so the picture ping-pongs once per run rather than once per boundary.

Two refusals, both deliberately per RUN rather than per stack:
- a boundary the shader cannot draw stops the run and is drawn its own way (host or
  another device pass), while the pointwise boundaries on either side still share;
- a run whose union is longer than the shader's sixteen coefficients entries stops before
  the overflow, so nothing is dropped.

A boundary whose own effects are all at their identity is folded INTO a run and counted,
because it draws the picture it was given; on its own it is left to the caller, which
draws one pass that changes nothing rather than two that each do.

## The measurement

`cargo test --release -p or_render --test adjustment_cost -- --ignored --nocapture fused_boundaries`,
four adjacent boundaries of pointwise effects:

| shape | boundaries | device passes | median | notes |
|---|---|---|---|---|
| four effects per boundary | 4 | **1** | 20.01 / 20.03 / 20.29 ms | exactly the 16 entries the shader holds |
| five effects per boundary | 4 | **2** | 21.60 / 22.31 / 22.74 ms | union 20 > 16, so the run splits |

Delta **1.5–2.7 ms** per frame at 1080p, three runs. The knob is the shader's own
capacity, because that is the only thing that can split a run while holding the arithmetic
fixed: a MASKED boundary is not a knob, since a stack containing one the device cannot
draw takes the host route for the whole stack — that is the documented refusal, not a
split.

## Why the count lanes had to become thread-local

The pass count was a process-wide `AtomicUsize`. Two lanes asserting "one pass" and
"three passes" passed one at a time and failed together: the suite draws from several
threads on a shared device, so each lane's count included the other lane's passes. The
counters are now `thread_local!`, which answers the only question a lane asks — *how many
passes did the stack I just composed take* — and the lanes went from flaky to stable over
repeated runs.

## The lanes

| lane | claim | proven red |
|---|---|---|
| `two_adjacent_boundaries_draw_one_pass_and_the_same_bytes` | two boundaries, one pass, byte-identical to the host pipeline applied twice | forcing `run < 2` → *two adjacent boundaries took two device passes instead of one* |
| `a_boundary_the_shader_cannot_draw_splits_the_run` | a blur boundary keeps its own pass and the stack still matches | — |
| `an_identity_boundary_inside_a_run_is_free` | an identity boundary folds in and changes nothing | dropping the union → *an identity boundary changed the picture* |

Both proven-red mutants were reverted from `/tmp/lib.fuse`.

## What is still NOT claimed

- Two LAYERS are still never merged: that remains structural.
- No encoded profile reuses anything: an MP4 is one inter-frame stream.
- A fused run still costs one full-frame pass; fusing removes passes, it does not make a
  pass free.

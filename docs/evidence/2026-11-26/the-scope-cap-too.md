# The scope cap too

Date: 2026-11-26
Host: Debian 13, Intel i5-13500T (20 logical cores), Rust workspace at
`0378cb5f` + this increment.

## What was wrong

The same shape as the blur cap, found by asking where else it appears:
`scope_band_count` in `crates/or_render/src/scopes.rs` split a frame into
`cores.clamp(1, MAX_SCOPE_WORKERS)` bands, and `MAX_SCOPE_WORKERS` was **8**.

The blur round had already corrected the identical constant in
`crates/or_render/src/lib.rs` from 8 to 16 on this host, for the identical reason
(bands contend for memory bandwidth past a saturation point). The scopes module
kept its own eight because it has its own copy of the decision.

## The measurement

`preview_scopes`, the trace stage the previous round added, at 1280×720 through
`preview_playback_benchmark`, two runs each:

```
eight workers:    median 2.276 ms, 2.186 ms
sixteen workers:  median 1.772 ms, 1.896 ms
```

A 20–25 % reduction on a stage worth about a fifth of a preview frame's budget.
Smaller than the blur's gain because a scope walk is a bag of increments rather
than a window sum, and it is bandwidth-bound sooner.

## The fix

`MAX_SCOPE_WORKERS` is 16, hoisted from a function-local constant to module
scope so a lane can name it, with the measurement in the doc comment.

## The lane that keeps the two in step

The blur cap has `a_small_frame_blurs_on_one_band`, which asserts the shipped cap.
The scopes module had only `a_small_frame_is_not_split_and_still_measures_the_same`
— the threshold, not the cap. `a_large_frame_is_banded_to_the_shipped_cap` now
asserts BOTH that the band count follows the constant AND that the constant is
16, so changing either alone fails:

```
const MAX_SCOPE_WORKERS: usize = 8;   → assertion `left == right` failed
```

## What this does NOT establish

- One host, one memory subsystem, as with the blur cap. The saturation point on a
  32-core server is not measured.
- It is not a GPU scope. The walk is CPU.
- The 20–25 % is smaller than the 1.5× the blur saw, so a reader should not carry
  one number across to the other.
- 1280×720 is the preview canvas for the fixture; a 1080p scope would move more in
  absolute terms and the ratio is not measured here.

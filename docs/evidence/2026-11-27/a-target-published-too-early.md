# A target published too early

Occurred: 2026-11-27. Hosts: Debian (the reproduction), Windows (`C:\Users\hp\src\or-mission`, where it was first seen).

## How it appeared

The Windows workspace gate came back `WIN_WS passed=1754 failed=1 ignored=30`:

```
test darken_and_lighten_pick_per_channel ... FAILED
thread 'darken_and_lighten_pick_per_channel' (17176) panicked at crates\or_render\tests\blend_modes.rs:67:9:
lighten channel 1: expected [128, 192, 200, 255], got [128, 255, 0, 255]
```

The lane composites `[64, 192, 30, 255]` under `[128, 128, 200, 255]` with `Lighten`,
which is `max` per channel: `[128, 192, 200, 255]`.

The first thing I did was the wrong thing: the increment in flight (`8560d4c8`) touched
only `process_visual_rgba`, which `composite_layers` never calls, so I re-ran the lane.
It passed. Twenty consecutive runs passed. That is how a real race gets filed as a flake.

## The reproduction

A throwaway example drove `composite_layers` from four threads, three hundred frames
each, into a 8×8 target, and compared every frame against the single-threaded answer:

```
expected [128, 192, 200, 255]
      4 WRONG [64, 192, 30, 255]
```

Four frames out of twelve hundred returned **the picture before the blend** — the
backdrop, untouched, with the lighten layer missing entirely. Not a rounding difference:
the blend did not happen.

## The cause

`compose_into_on` keeps its pool of two render targets, and a stack that names a blend
mode checks out three: an `accum` to composite into, a `scratch` to hold the backdrop the
shader samples, and a second `scratch` per blended layer. The command buffer that writes
them is finished at the end of the function and submitted there.

But the targets were handed back to the pool **inside** the recording loop:

```rust
self.return_target(scratch);      // before the encoder is submitted
...
self.return_target(accum);        // before the encoder is submitted
...
self.queue.submit(Some(encoder.finish()));
```

`return_target` only takes the pool's mutex, so from that moment any other thread calling
`checkout_target` can be handed a texture a command buffer still has outstanding work
for. On a single-threaded preview nothing is racing, which is why it survived every gate
until a test binary ran its lanes in parallel.

## The fix

Every target a segment checks out is collected and returned after the submit:

```rust
let mut returned: Vec<TargetTexture> = Vec::new();
...
returned.push(scratch);
...
returned.push(accum);
...
self.queue.submit(Some(encoder.finish()));
for target in returned {
    self.return_target(target);
}
```

The reproduction went from four wrong frames out of twelve hundred to zero, twice.

## Why the lane is not a race

The first lane I wrote spawned four threads over six hundred frames each and asserted
every frame. On the broken build it failed **once in eight runs**. A lane that is green
on what it names seven runs out of eight is worse than no lane: it converts "unproven"
into "looks fine".

So the lane asserts the RULE instead. A thread-local flag is set while a segment records
and cleared after its submit; `return_target` increments `PREMATURE_TARGET_RETURNS` if it
is called while that flag is set. `a_blended_frame_publishes_its_targets_only_after_the_submit`
composites twenty blended stacks and requires the counter to be zero.

| build | result |
|---|---|
| targets returned inside the recording loop | `assertion left == right failed: a pooled target must not be published while its thread is still recording into it` |
| targets returned after the submit | `test result: ok. 11 passed` |

Deterministic in both directions, in ten milliseconds, on any host.

## The guard the counter needed, and why it has no lane

The counter is only a proof while "this thread is recording" is cleared on every way out
of a recording. I first wrote it as a `store(true)` at the start and a `store(false)` after
the submit — which is correct today, because every check that can fail (layer validation,
the size limits) happens BEFORE a recording begins, so the record-and-submit body has no
early return in it.

That is correctness by construction, not by test, and it is one `?` away from being
wrong: a mark left set would make every later return on that thread count as premature,
so the lane would report a defect in code that is correct. It is now an RAII guard that
clears on `Drop`, which needs no discipline from the next person to add a `?` there.

I tried to write a lane for it and withdrew it. Both `RgbaVideoLayer::new` and
`Nv12VideoLayer::new` validate their own buffers, so a layer that would fail mid-recording
cannot be constructed — the test panicked at its own fixture rather than at the compositor.
What shipped instead is the guard plus a comment stating exactly how much it is worth,
which is the honest shape: a mechanism that cannot fail today and a note saying so, rather
than a lane that would be testing a condition the code cannot reach.

## What this does NOT establish

- **The counter proves ordering, not memory safety.** It says no target was published
  while its owner was recording; it does not scan every other pool in the crate for the
  same mistake. `RgbaReadbackPool` and `Nv12ScratchPool` were read and both hold a lease
  until the readback is resolved, but neither has such a lane.
- **The Debian reproduction is the probe, not the lane.** Four wrong frames in twelve
  hundred was measured by a throwaway example that was deleted; the shipped lane never
  races.
- **The Windows occurrence was one failure in one run.** Twenty re-runs of that lane on
  that host passed *before* the fix, so the failure rate there was not measured — the
  rate above is from the Debian probe.

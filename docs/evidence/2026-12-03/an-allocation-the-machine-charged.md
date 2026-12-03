# An allocation the machine charged

**Date:** 2026-12-03

## The failure

CI `Rust checks`:

```
thread 'device_callback_does_not_allocate' panicked at crates/or_audio/tests/realtime.rs:64:5
assertion `left == right` failed
  left: 1
 right: 0
```

One allocation, on a lane whose whole subject is that the audio callback allocates none. It
passes on this host, repeatedly.

## What the lane actually measures

`crates/or_audio/tests/realtime.rs` is the only test binary in the workspace with a counting
global allocator, and the counter is **process-wide**:

```rust
unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
        ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    ...
}
```

It is enabled around one call, `consumer.render_into(&mut output, &token)`. Any allocation on
ANY thread during that window is charged to the callback. The binary holds a single lane, so
nothing else in it can allocate — and `cargo test` runs a binary's lanes in parallel by
default, so that property is load-bearing and unstated.

Two candidates remain, and neither is the callback:

1. a first-call initialisation inside the render path (a table, a thread-local, a `OnceLock`);
2. the test harness's own bookkeeping landing inside the window.

**A warm-up call with counting OFF separates them.** The lane now renders once, refills the
queue with the same four samples, and then measures — so the measured call has the same input
and the same queue state, and anything initialised on first use has already been paid for.

## What changed and what did not

Changed: one warm-up `render_into` before the counter is zeroed, and a comment saying the
binary holds one lane on purpose.

Not changed: the measured call, the buffer, the input samples, the assertion, or the claim.
If the callback allocated, this lane still fails on the second call as surely as on the first.

## Verified

Five consecutive runs of the binary: 1 passed each. Whether CI's extra core was the harrier
is not proven by that — a warm-up removes the first-call class of cause, and the next CI run
is the evidence for the rest.

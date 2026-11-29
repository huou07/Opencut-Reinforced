# A device the lanes take turns with

Date: 2026-11-29

## The symptom, which was not a failing test

`cargo test -p or_render --test gpu_grade_identity` failed between **zero and three** of
its twelve lanes on different runs, and every lane failed **at a different place**:

```
an_export_of_an_undrawable_grade_still_takes_the_host_route ... FAILED
  assertion `left == right` failed: luma differs from the reference
```

Sometimes it was that lane, sometimes another; sometimes `SIGSEGV` with no failing test
at all, and `cargo test --workspace` exited 101 having reported `passed=1760 failed=0`.
Three runs of the same binary, unmodified:

```
test result: FAILED. 11 passed; 1 failed
test result: FAILED. 11 passed; 1 failed
test result: ok. 12 passed; 0 failed
```

## What settled it

`cargo test -p or_render --test gpu_grade_identity -- --test-threads=1` passed **12/12,
five times in a row**. A lane that fails only when its neighbours run is a lane sharing
something its neighbours also use, and the byte comparison was the messenger.

## The cause

`crates/or_render/tests/support/mod.rs` already documented the rule:

> The application renders under a `Mutex` (`PreviewRuntime::render_lock`), so a test that
> let ten threads submit to one device at once would exercise a shape the product never
> has — and, on this host, one that intermittently crashes.

That module shipped two functions, `device()` and `render_lock()`, and exactly ONE test
file (`composite_background.rs`) called the second. The ten GPU binaries added afterwards
— the grade identity, blur, clarity, glow, sharpen, grain, VHS and compositor lanes —
called `device()` and never took the lock. Each lane composited, polled the shared queue
and mapped its own readback while eleven siblings did the same, so a readback could resolve
against a submission that was not its own.

## The fix

`support::device()` now returns the guard **with** the device:

```rust
pub fn device() -> Result<(&'static RenderDevice, std::sync::MutexGuard<'static, ()>), &'static str>
```

A lane writes `let Ok((renderer, _paint)) = support::device() else { return };` and holds
both for its whole body. The guard is returned rather than left to the caller because the
caller forgetting it is exactly what happened: a requirement stated in a doc comment was
met by one file out of eleven.

`device_unlocked()` exists for the one case that must prove something about a device it
could not create, and `composite_background.rs` — which took the lock by hand — lost its
five manual acquisitions, since taking the same `std::sync::Mutex` twice on one thread
would have deadlocked.

The new binding is `_paint` and not `_`: `let _ = ...` drops the guard at the end of the
statement and silently restores the race, which is the failure this slice exists to
prevent, hidden one character deep.

## Measured

| | Before | After |
|---|---|---|
| `gpu_grade_identity`, six runs | 0 to 3 lanes failing, varying | **12/12 every run** |
| `or_render` whole package, three runs | intermittent `SIGSEGV` | no failure |
| `cargo test --workspace` | exit 101 with `passed=1760 failed=0` | **2207 passed, 0 failed** |

## Still not claimed

The lanes are now serialised against each other, so a full-workspace run of `or_render` is
slower than it was. That is the right trade for a suite whose failures were unreproducible:
a lane that fails one run in three teaches people to re-run rather than to read, and this
project already has a rule about what a flaky check is worth.

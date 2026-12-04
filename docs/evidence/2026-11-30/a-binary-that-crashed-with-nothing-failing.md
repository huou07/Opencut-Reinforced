# A binary that crashed with nothing failing

Date: 2026-11-30
Host: Debian 13, Intel UHD 770.

## What the gate said

A full `cargo test --workspace` run exited **101** and printed:

```
error: test failed, to rerun pass `-p or_render --lib`
Caused by:
  process didn't exit successfully: …/or_render-39ee43fe7f6fd497 (signal: 11, SIGSEGV: invalid
  memory reference)
```

**Zero failed assertions.** 33 test binaries had already reported `ok`, and the line that mattered
was a SIGNAL, not a result. `cargo test -p or_render --lib` then passed 138 lanes three times in a
row — which is the signature of a race, not of a broken lane.

## The cause, which the project already knew about

`crates/or_render/tests/support/mod.rs` documents it in as many words:

> *the application renders under a `Mutex` (`PreviewRuntime::render_lock`), so ten test threads
> submitting to one device at once exercises a shape the product never has. On this Debian host that
> shape intermittently CRASHES the binary (a bare `SIGSEGV`, no failing test).*

That was fixed for the INTEGRATION tests in `e84e8ef0`, where `support::device()` returns the device
and its guard together. The twelve lanes inside `crates/or_render/src/lib.rs` were left behind: each
called `RenderDevice::new()` on its own, so a `--lib` run put a dozen threads on one adapter.

Eleven of the twelve now go through a `shared_device()` helper in `tests` that takes the same
process-wide lock and returns the guard with the device. The twelfth is inside an `#[ignore]`
measurement probe, so it never runs in the suite.

**The guard is bound to `_paint`, never `_`.** Binding it to `_` drops it at the end of the statement
and silently restores the race — which is the whole reason the helper returns the guard rather than
the device.

## Verified

- `cargo test -p or_render --lib` — 138 passed, three consecutive runs.
- `cargo test --workspace` — **2292 passed / 0 failed**, twice, exit 0 both times.

## The lesson

A suite can be green and a binary can die. The gate's own summary counted PASSED and FAILED and
reported `failed=0` for a run whose exit code was 101 — because a process killed by a signal never
writes a `test result` line to count. **The exit code is the fact; the summary is a reading of the
log.** Reading only the summary would have shipped a `cargo test` that crashes.

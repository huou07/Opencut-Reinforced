# A dead-code lint was hiding an unbounded accept loop

Date: 2026-11-24
Revision found: `6d3f590b`
Commit that fixes it: `ba87d745`

## Observed

The first full-workspace clippy run on Windows (`ssh win11`, Core 5 120U, after
the documented `LIBCLANG_PATH`/`PATH` block) failed in exactly one crate:

```
error: constant `MAX_CONCURRENT_CONNECTIONS` is never used
error: struct `ConnectionBudget` is never constructed
error: struct `ConnectionPermit` is never constructed
error: associated items `new` and `try_enter` are never used
error: unsafe impl missing a safety comment
error: unsafe impl missing a safety comment
error: unsafe block missing a safety comment
error: could not compile `or_ipc` (lib) due to 7 previous errors
```

at `crates/or_ipc/src/server.rs:54,60,67,72` and
`crates/or_ipc/src/windows.rs:143,187,390`. The same invocation was clean on
macOS and Debian, which is why earlier rounds never saw it.

## What it actually was

Four of the seven are dead-code lints, and dead code that a compiler reports on
one platform only means the other platform does not reach it. Following that:

- `crates/or_ipc/src/server.rs:54` `const MAX_CONCURRENT_CONNECTIONS: usize = 64;`
- `crates/or_ipc/src/server.rs:60` `struct ConnectionBudget { live: Mutex<usize>, limit: usize }`
- `crates/or_ipc/src/server.rs:67` `struct ConnectionPermit { budget: Arc<ConnectionBudget> }`
- `crates/or_ipc/src/server.rs:71-91` `ConnectionBudget::new` and `try_enter`

are used **only** by the Unix accept loop, `#[cfg(any(target_os = "linux",
target_os = "macos"))] fn serve(...)` at `crates/or_ipc/src/server.rs:427`:

```rust
let connections = Arc::new(ConnectionBudget::new(MAX_CONCURRENT_CONNECTIONS));
// ... per accepted socket:
let Some(entered) = connections.try_enter() else {
    // At the cap, answer nothing and drop: a caller that retries gets
    // its work served on the next attempt, and the accept loop keeps
    // draining instead of growing without bound.
    continue;
};
thread::spawn(move || {
    let _permit = entered;
    // ...
});
```

The Windows accept loop, `pub(crate) fn serve(...)` at
`crates/or_ipc/src/windows.rs:370`, had **no cap at all**. It connected, took
the instance, and spawned:

```rust
std::thread::spawn(move || { /* handle_request, FlushFileBuffers, DisconnectNamedPipe */ });
```

while its own comment two lines above said:

> Serve each connection on its own thread, exactly like the Unix accept loop, so
> a render never queues preview, queries or edits behind it

So on Windows a single local process that opens named pipes in a loop grows one
thread per connection until the host runs out of threads, and the Unix host
refuses past 64 and drops the connection. The two hosts did not enforce the same
policy, and only one of them had a written reason for its number:

> A cap keeps a local process that opens sockets in a loop from turning into
> unbounded threads; work beyond it is dropped rather than queued, so a caller
> retries instead of waiting behind a flood.

The lint was the symptom. The defect was a policy that existed on two platforms
and silently did not exist on the third.

The three `unsafe` errors were smaller but real gaps in the lint the repository
holds itself to (`undocumented_unsafe_blocks`): `unsafe impl Send for PipeHandle {}`
at `windows.rs:143` and `unsafe impl Send for PipeStream {}` at `:187` carried
ordinary `//` comments rather than `// SAFETY:`, and the second
`unsafe { GetLastError() }` in the connect path (`windows.rs:390`) had no comment
while its neighbour on the line before did.

## Fix

- `MAX_CONCURRENT_CONNECTIONS`, `ConnectionBudget`, `ConnectionPermit`,
  `ConnectionBudget::new` and `try_enter` became `pub(crate)` so both accept
  loops spend **one** budget instead of the Windows loop keeping a private copy
  that could drift from the Unix one.
- `crates/or_ipc/src/windows.rs` builds the budget before the loop, takes a
  permit per connection and hands it to the worker (`let _permit = entered;`),
  so the permit is returned when the worker returns however it returns.
- On a full budget the loop calls the new `PipeHandle::disconnect_and_reuse` and
  keeps draining. That is the named-pipe equivalent of the Unix loop closing the
  socket: the caller's connect fails, it retries, and no work is queued that the
  server has decided not to run. `disconnect_and_reuse` does **not** close the
  handle, so `Drop` still closes exactly one.
- The three missing `// SAFETY:` comments.

## Proof

Two tests in `crates/or_ipc/src/server.rs` pin the guard itself, because a cap
nobody tests is a comment:

- `the_connection_budget_refuses_past_its_limit_and_returns_dropped_permits` —
  a limit of 2 admits two permits, refuses the third, admits again after one is
  dropped, and is fully available once both are.
- `the_default_cap_is_the_value_both_accept_loops_document` — `== 64`, so a
  silent change to the shared constant fails a test rather than moving both
  loops at once.

Measured on both hosts that build this module:

| Host | Command | Result |
|---|---|---|
| Debian 13, i5-13500T | `cargo clippy -p or_ipc --all-targets --locked -- -D warnings` | clean, exit 0 |
| Debian 13, i5-13500T | `cargo test -p or_ipc --locked` | 9 + 11 + 4 passed, 0 failed |
| Windows 11, Core 5 120U | same clippy invocation | clean, `Finished dev profile in 21.54s` |
| Windows 11, Core 5 120U | `cargo test -p or_ipc --locked` | 10 + 11 + 4 passed, 0 failed |
| macOS, M5 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean, exit 0 |

Windows runs one more test than Debian because
`windows::tests::a_client_that_says_nothing_is_dropped_at_the_handshake_deadline`
only exists where named pipes do — the same asymmetry that hid this defect in the
first place.

## The transferable part

A platform-conditional module can hold a defect that the other platforms cannot
see, and the compiler's dead-code lint is what surfaces it: code that is live on
Linux and dead on Windows is either mis-gated or not used at all, and both are
worth reading. The repository already gates clippy on all three hosts; this is
the first time that gate found a behaviour difference rather than a formatting
one. Any new `#[cfg]` accept path, queue or worker pool should be checked for
"does the other platform have this policy too" before it lands.

A second lesson, smaller: `CLIPPY_EXIT=$?` after a pipe reports the exit code of
the last command in the pipe (`tail`), not of clippy. The macOS run was
re-measured with the exit code captured directly — `cargo clippy ... > log; echo $?`
— before that host was recorded as passing here.

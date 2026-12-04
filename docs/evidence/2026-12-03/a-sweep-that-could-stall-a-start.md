# A sweep that could stall a start

**Date:** 2026-12-03

## What CI said

`a_motion_render_does_not_block_queries` (in `crates/or_ipc/tests/live_host.rs`), once:

```
the motion handler should start: Timeout        (:739)
```

It passed five consecutive runs here, in **0.03 s** each. A lane that fails on a two-core
runner and passes in 0.03 s on a twenty-core workstation is a candidate for a timing
assumption, not a broken assertion.

## What the code does on the START path

`LiveProjectHost::start_shared` calls `sweep_dead_runtime_directories()` **before** it
creates its own runtime directory. The sweep walks `std::env::temp_dir()` looking for
`or-ipc-<uuid>` entries and asks of each socket whether it still answers:

```rust
match UnixStream::connect(&socket) { … }
```

`UnixStream::connect` has **no timeout**. Measured here: 200 connects against a listener
whose accept loop was not draining did not finish in two minutes; the same 200 with a 50 ms
deadline took **0.8 ms**. So the sweep can park on a socket some other process owns, and it
parks on the path that starts a session.

## The change

`SWEEP_CONNECT_TIMEOUT = 200 ms`, and the connect is delegated to a thread that may be
abandoned (`std::os::unix::net::UnixStream` has no `connect_timeout` in std). A timeout
means **ALIVE**, not dead: removing a live endpoint's directory would break a session that
is merely busy, and keeping a stale one costs one retry.

## What this does NOT claim, and it matters

- **The hang was not reproduced.** `UnixListener::bind` asks for the platform default
  backlog (128 on Linux), so a test cannot fill it with the handful of connections it can
  hold open. A sabotage that raises the deadline to 60 s leaves the new lane **GREEN**.
- **It is not proven to be the cause of the CI failure.** That lane failed once out of many
  runs and passes 5/5 locally. Several things sit on the START path; what this removes is a
  way for START to stall without evidence that it did.

The lane `a_socket_nobody_accepts_on_does_not_block_the_sweep` proves the bounded answer and
the "a listener is alive" verdict. That is all it proves, and the comment beside it says so
rather than implying a reproduction.

## Why write it down at all

Because the honest form of "I made START bounded" is not "I fixed the CI timeout". A later
reader deciding whether this explanatory weight is warranted needs to know the difference
between a measured hazard and a measured cause, and the sweep was a real hazard on the
product's own start path regardless of which test noticed.


## What the Windows build then said

Running the sweep lane on `windows-latest` failed it, and the failure was correct:

```
server::tests::a_runtime_directory_whose_server_is_gone_is_collected_at_the_next_start
test result: FAILED. 10 passed; 1 failed
```

The sweep does not behave the same way on Windows. Its endpoint is a **named pipe**, not a
file in the runtime directory, so the sweep cannot ask a socket whether it answers; it
decides by the directory's AGE and keeps anything younger than an hour. A lane cannot
fabricate an old modification time without a platform call, and a directory a lane creates
is always "young" — so on Windows the lane was asserting Unix behaviour on a platform that
deliberately does not share it.

The lane is now `#[cfg(any(target_os = "linux", target_os = "macos"))]` with that reason
written above it. **The Windows rule is NOT covered by a lane**, and that is stated rather
than implied: the honest options were a platform-specific age injection or no lane, and the
second is smaller than it looks because the rule is one comparison beside a comment.

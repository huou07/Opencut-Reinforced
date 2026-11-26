# The save window measured, not guessed

Last reviewed: 2026-11-26

## Why this page exists

`docs/evidence/2026-11-16/busy-save-under-load.md` widened the Windows replacement
retry from ~36 ms to 267 ms after one `Remote(DestinationBusy)` inside a full
`cargo test --workspace`. Its own *Limits* section closed with the admission that
267 ms was "a judgement, not a measurement of the worst burst", and named what
would be needed to replace it: "instrumenting a full suite run on Windows with a
timestamped failure log".

This is that instrumented run, and it says 267 ms is still about fourteen times
too small for a loaded machine.

## The measurement

`replace_file`'s retry loop was taught to append one line per retried replacement:
the outcome (`ok` or `gave_up`), the attempt count, the elapsed time, and the raw
OS code. Logging into the child `or.exe`'s stderr did not work — cargo captures the
test's own stdout, not a grandchild's — so the log is a file the child appends to
directly.

With the file-layer attempts raised to 4000 (so the layer never gave up first), a
full `cargo test -p or_cli` run on Windows produced:

```
gave_up attempts=60 elapsed_us=3688350 code=5
```

**A project file stayed un-replaceable for 3.688 seconds.** `code=5` is
`ERROR_ACCESS_DENIED`, which is how `MoveFileExW` reports a destination held open
by another process. Sixty attempts in 3.688 s is consistent with the 64 ms backoff
cap: the loop was not slow, the destination was simply not free.

The same instrumentation on the ordinary suite shows what a save normally costs
when it *does* contend:

```
ok attempts=7  elapsed_ms=212
ok attempts=10 elapsed_ms=407
ok attempts=13 elapsed_ms=606
ok attempts=14 elapsed_ms=668
ok attempts=16 elapsed_ms=801
ok attempts=17 elapsed_ms=868
ok attempts=19 elapsed_ms=995
ok attempts=20 elapsed_ms=1064
```

Every one of those is past the shipped 267 ms window, which is why the suite failed
about three runs in ten before the fix and never after it.

## The change

The retry moved **up**, above the file layer, rather than getting wider inside it.

| | file layer (`or_core::project_storage`) | explicit save (`or_core::project_file_session`) |
|---|---|---|
| budget | 267 ms (unchanged) | **8 000 ms** |
| attempts | 8 fixed | until the budget expires |
| backoff | 5→64 ms exponential | 50 ms flat |
| who pays | every caller, including autosave | only a save the person asked for |

Eight seconds is twice the 3.688 s measurement, because the number to beat is the
worst observed stall and not the typical one. The split matters: a four-second
`MoveFileExW` loop inside the storage layer would block the autosave — the thing
that exists to protect unsaved work — while a save the person asked for is the one
action whose whole cost is the wait.

**The base is re-read between attempts.** A destination that has been busy for
seconds is exactly where another process may have written in the meantime, and
outlasting that lock in order to overwrite the newer file would defeat the exact-base
check that runs before the first attempt. A newer file stops the save as
`PROJECT_FILE_CHANGED` instead.

The file layer's own window stays where it is. It is still the right size for its
question — one scanner pass over one file — and an ordinary save still completes on
the first attempt, paying nothing.

## What the lanes assert

`crates/or_core/src/project_file_session.rs`:

- `a_save_outlasts_a_destination_that_stayed_busy_for_seconds` — asserts the budget
  is **at least twice 3 688 ms**, then that an attempt refused twice still lands on
  the third try;
- `a_destination_that_never_lets_go_is_reported_as_busy` — the budget is spent
  trying (`attempts > 1`) and the exhausted case is `DESTINATION_BUSY`;
- `a_busy_wait_that_uncovers_a_newer_file_refuses_instead_of_overwriting` — the base
  check runs **before** another attempt, and the answer is `PROJECT_FILE_CHANGED`;
- `a_permanent_failure_is_not_retried_by_the_outlast` — `DESTINATION_EXISTS` is
  attempted exactly once.

`apps/or_app`: `a save that outlasts a lock says it is still saving` holds the save
open and asserts "Saving…" is absent immediately and present after the 200 ms
notice delay; `project_error_message_test.dart` asserts the busy sentence names the
lock and the next step.

## Mutants

Each restored afterwards.

| mutant | result |
|---|---|
| drop `base_still_ours()?` from the loop | `a_busy_wait_that_uncovers…` **red** (`left: DestinationBusy, right: ProjectFileChanged`) |
| let a permanent failure fall into the retry | `a_permanent_failure_is_not_retried…` **red** |
| budget of `Duration::ZERO` | `a_save_outlasts…` **red** |
| remove `_announceSlowSave()` | widget lane **red** (`Found 0 widgets with text "Saving…"`) |
| remove the `DESTINATION_BUSY` sentence | `project_error_message_test.dart` **red** |

## What this does NOT establish

- It does not claim 3.688 s is the worst stall on any machine. It is the worst
  observed on this Windows host under a full-suite load; a loaded CI box with a more
  aggressive scanner could exceed it, and the number would then be too small again.
- It does not make the save non-blocking. Eight seconds is a budget, and an exhausted
  one still reports `DESTINATION_BUSY`.
- It does not measure the app's "Saving…" against a real locked file — the widget
  lane holds the gateway call open rather than contending for a handle, because a
  widget test cannot reliably produce a Windows sharing violation on the Debian gate.

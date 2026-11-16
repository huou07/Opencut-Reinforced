# A save window sized for a contended file, not a contended machine

Last reviewed: 2026-11-16

## The failure

A full `cargo test --workspace` on Windows failed:

```
test sequence_settings_use_generic_application_requests_over_ipc_v1 ... FAILED
thread panicked at crates\or_ipc\tests\live_host.rs:237:19:
called `Result::unwrap()` on an `Err` value: Remote(DestinationBusy)
```

**Eight isolated re-runs of the same test passed.** This is the second occurrence:
an earlier one was recorded on 2026-11-15 as a flake and deliberately not fixed,
on the reasoning that the retry window was measured and sufficient.

## Why that reasoning was incomplete

The window was sized from a measurement of **one file being scanned**: with
Defender's on-access scan on the destination, the longest un-replaceable stretch was
5.25 ms over 6 rounds, and 5 000 unattended write-and-replace cycles produced zero
failures — about 6.5× margin against the 34 ms empirical ceiling.

That measurement is about a **contended destination**. A whole-suite run is a
**contended machine**: many test binaries write project files at the same time, and
each of them is a file a scanner and the search indexer can pick up. The old window
(5 attempts, 2+4+8+16 = 30 ms of backoff, ~36 ms wall) was the right size for the
first question and too small for the second.

The distinction is the lesson: *"the window is sufficient"* was true of the
experiment and false of the workload.

## The change

| | before | after |
|---|---|---|
| attempts | 5 | **8** |
| backoff | 2+4+8+16 = 30 ms | **5+10+20+40+64+64+64 = 267 ms** |
| cap | 16 ms | **64 ms** |
| wall | ~36 ms | **~275 ms** |

Bounded below 400 ms so a genuinely locked file still reports rather than hangs.

**The normal path pays nothing.** The backoff only runs after a failed
`MoveFileExW`, so a save that does not contend completes on the first attempt
exactly as before. The wider tail is paid only when the destination is actually
busy — and there the trade is a 267 ms stall against a lost edit. A save is a
user-initiated action with nothing animating; the old bound ("inside one frame at
30 fps") was a preview-tick budget applied to an operation that is not a frame.

## What the test now asserts

`the_replace_retry_window_outlasts_another_process_and_still_ends` replaces
`…_stays_inside_one_frame`, and asserts three things instead of one:

- the total backoff is **267 ms** (the arithmetic, pinned);
- it is **at least 100 ms**, so a burst from another process is outlasted rather
  than raced;
- it is **at most 400 ms**, so a locked file still reports;
- the cap holds at 64 ms and the first retry is shorter than the last.

The first draft of this assertion was wrong by construction: `5 << attempt` starting
at `attempt = 1` gives 10, 20, 40, 80 — I had written the schedule I meant in the
table and the shift I meant in the code. The test caught it as `left: 326ms`.

## Three-host gates at `9df6a9a2`

| host | Rust | failed | ignored |
|---|---|---|---|
| macOS | **1 217** | 0 | 34 |
| Debian | **1 216** | 0 | 34 |
| Windows | **1 196** | 0 | 34 |

The Windows run is the one that had failed: `RESULT exit=0` at this revision, with the
suite's full parallel load, which is the condition the old window could not cover.

## Limits

- 267 ms is a judgement, not a measurement of the worst burst. Measuring that would
  mean instrumenting a full suite run on Windows with a timestamped failure log,
  which the gate does not collect. What this page *does* record is the concrete
  evidence that ~36 ms is not enough under load, which is the part that was wrong.
- The `destination_tests` suite still covers the permanent-failure path, so a real
  permission problem is reported immediately rather than after 267 ms.

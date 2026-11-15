# A Windows save that reports a busy file when nothing is open

Date: 2026-11-15. Host: Windows Core 5 120U, revision `4ecb9f6d`.

## What was observed

The first full `cargo test --workspace` on this host after it came back stopped at
`or_cli`'s `semantic_cli` with one failure:

```
attached_cli_and_direct_live_host_access_share_one_session ... FAILED
panicked at crates\or_cli\tests\semantic_cli.rs:1302:28:
called `Result::unwrap()` on an `Err` value: Session(ProjectFileSessionError {
  code: DestinationBusy,
  detail: "the project file is open in another program; close it and save again" })
```

Re-run alone: **passes**. Re-run as the full suite: **passes** (1 057 passed,
0 failed, 33 ignored). So it is intermittent: one failure in two full runs, never
in isolation.

## Why this is a flake and not a product defect

The save goes through `save_project_file_atomic`, whose Windows path is
`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`, retried on `ERROR_ACCESS_DENIED`
(5) and `ERROR_SHARING_VIOLATION` (32) for **5 attempts, 1+2+4+8+16 ms of
backoff** (`REPLACE_ATTEMPTS`, `replace_backoff`, pinned by
`the_replace_retry_window_stays_inside_one_frame`). Those two codes are exactly
what a **virus scanner's first pass** produces on a file that was just written, and
a full parallel suite writes far more of them than a single test does.

The test's own file is not shared with any other test: `TestDirectory` builds a
unique path from the process id and an atomic counter, and each test binary is one
process. Nothing in the tree holds a second handle on it.

So the retry window was exhausted by the scanner, not by a program.

## Why it is not simply "the test's fault"

The message the failure produces is the one a user would see, and it is **honest**:
`DestinationBusy` exists precisely so a locked destination says something a person
can act on rather than "Access is denied". The defect-shaped part is that a user
who has nothing else open can still see it, because the window is deliberately
short (30 ms of sleep, inside one frame at 30 fps) and a busy host can lose a save
to a scan.

## What was done, and what was not

- **Not changed: the retry window.** Raising it past 40 ms turns a rare misleading
  message into a *visible stall on every genuinely locked save*, which is worse and
  which the spec pins (`docs/specs/features/project-lifecycle/spec.md`). The measured
  trade is recorded in `docs/reference/quality.md`.
- **Not changed: the test.** Weakening it to accept `DestinationBusy` would hide
  the one signal that tells us the window is too small.
- **Recorded here**, with the exact revision, the exact failure, the passes that
  bracket it, and the mechanism.

## What would close it properly

A save that reports busy could retry at the **caller** — the app, not the file
layer — with a visible "saving…" state and a longer budget, because a person
waiting 100 ms on a save is not the same as a 100 ms stall on every keystroke. That
is a product decision about where the budget belongs, and it is named here rather
than taken.

## Reproduction command

```
ssh win11 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\Users\hp\win_tests.ps1'
scp win11:C:/Users/hp/win-tests.log /tmp/win.log
iconv -f UTF-16LE -t UTF-8 /tmp/win.log | grep -E "FAILED$|DestinationBusy"
```

Two runs at `4ecb9f6d`: one failure, one clean run of 1 057 passed.

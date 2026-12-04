# 2026-11-13 — Windows save: sharing-violation stress, and the message it was hiding

Last reviewed: 2026-11-13

Scope: the Windows host (`ssh win11`, Intel Core 5 120U, Windows 11 build 26200),
repo `C:\Users\hp\src\or-mission` at `1bfd72e4`, clean tree. The retry fix landed
in `9e27bcd3`; this pass measures whether it is the right size and finds a defect
in how its failure is reported. Work happened in `C:\orb\tmp\`; no tracked file
was modified by the harness.

## What the code does now

| Item | Value | Where |
|---|---|---|
| attempts | `REPLACE_ATTEMPTS = 5` | `crates/or_core/src/project_storage.rs:365` |
| backoff | `min(1 << n, 16 ms)`, n from 1 | `:381` |
| actual sleeping | 2 + 4 + 8 + 16 = **30 ms** | `:357` |
| retried codes | `ERROR_ACCESS_DENIED` (5), `ERROR_SHARING_VIOLATION` (32) | `:373` |
| final error | `ProjectStorageError::Replace(io::Error)` → `"project file replacement failed: {error}"` | `:162` |

The spec said "up to five attempts inside a **40 ms** window". One failed
`MoveFileExW` under a held handle measures **min 0.19 / mean 0.224 / max 0.294 ms**
(release, n=10; debug mean 0.462), so the wall is 30 ms of sleep plus ~1.1 ms of
five calls — **~36 ms, not 40**. Measured timestamps of each attempt in one save:
`0.99 / 4.13 / 9.49 / 19.00 / 36.17 ms`, `wall_ms = 36.38`.

## Is the window big enough?

| Hold before release | Save | Elapsed | Original SHA unchanged | Temp left | Result |
|---|---|---|---|---|---|
| 0 ms | ok | 3.50 ms | (rewritten) | 0 | — |
| 5 ms | ok | 8.02 ms | (rewritten) | 0 | — |
| 20 ms | ok | 37.03 ms | (rewritten) | 0 | — |
| 30 ms | ok | 38.07 ms | (rewritten) | 0 | — |
| **35 ms** | **fail** | 35.65 ms | yes | 0 | `Access is denied. (os error 5)` |
| 37 / 38 / 39 / 41 ms | fail | 35.7–37.8 ms | yes | 0 | same |
| 100 / 500 / 2000 ms | fail | 36.3–38.0 ms | yes | 0 | same |
| forever | fail | 52.86 ms | yes | 0 | same |

An exclusive handle (`share=0`) produces the same table. The empirical boundary
over 72 trials, with each release timestamped against the save's start:
`MAX_SUCCESS_OFFSET_MS = 34.03`, `MIN_FAILURE_OFFSET_MS = 35.98`, 18/72 successes.

Against a real adversary, the window passes with margin. With Defender's on-access
protection enabled on the destination, the longest observed un-replaceable stretch
was **5.25 ms** across 6 rounds, and 5 000 unattended write-and-replace cycles
produced **zero** failures. **Recommendation: do not widen it** — ~6.5x margin over
the measured ceiling, and a wider window only lengthens the stall a genuinely
locked file causes.

## Invariants

- **Atomic.** 3 concurrent byte-level readers ran 24 198 reads across 60 saves
  (15 of them contended); each read was also decoded through `load_project_file`.
  `torn = 0`, `undecodable = 0`.
- **Original preserved.** Every failing row above has `before_sha == after_sha`,
  the file reopens as the previous base, and `leftover_tmp = 0`.
- **Finite.** `hold-forever` returns an error in 36–53 ms; no hang. After the lock
  is released the session stays dirty and the next save publishes the edit
  (`dirty_after_failure = true` → `retry_ok = true` → `on_disk_name = "renamed"`).
- **Actionable message — this one FAILED.** The GUI showed
  `STORAGE_FAILURE: project file replacement failed: Access is denied. (os error 5)`
  and the CLI over `--attach` showed
  `SERVER_STATE_ERROR: local IPC server state rejected the request`.

## The defect that measurement exposed

Two different wrong things about one event. `ERROR_ACCESS_DENIED` is how
`MoveFileExW` reports "someone else has this open", so the GUI's message sends the
user to inspect permissions that were never the problem; and the IPC path
(`crates/or_ipc/src/server.rs:477`) collapsed the whole class into
`ServerStateError`, which has no message payload and blames the IPC server for a
file lock.

Fixed by giving the exhausted-retry case its own identity at each layer — a
`DestinationBusy` storage error, a session error code, an IPC code and a CLI
translation — all saying *"the project file is open in another program; close it
and save again"*. A permanent replacement error keeps the raw OS detail, because
there the OS word is the only clue. The unit test
`an_exhausted_sharing_violation_names_the_real_cause` asserts the useful message
appears and that the word "denied" does not.

## What this page does not prove

The original 2026-11-12 gate failure was **not** reproduced from cold. With
Defender real-time protection on and no exclusions, neither 5 000 unlocked
write-and-replace cycles nor a per-file scan made a *save* fail. So "a scanner
holds a freshly written `.orproj` for a few milliseconds" is demonstrated, while
"that specific holder caused that specific historical failure" remains an
inference. No claim is made that the retry window would survive a lock held for
longer than it — that is the documented behaviour, not a bug.

## Reproducing

```
ssh win11 "cd /d C:\orb\tmp\or-save-lock2 && cargo build --release"
ssh win11 "C:\orb\tmp\or-save-lock2\target\release\or_save_lock_harness.exe matrix 3"
ssh win11 "C:\orb\tmp\or-save-lock2\target\release\or_save_lock_harness.exe precise"
ssh win11 "C:\orb\tmp\or-save-lock2\target\release\or_save_lock_harness.exe dirty"
ssh win11 "powershell -NoProfile -ExecutionPolicy Bypass -File C:\orb\tmp\or-save-lock\e2e.ps1 -HoldMs 500"
```
Evidence archive: `C:\orb\tmp\or-save-lock\` (schema_version 1, `README.md`).

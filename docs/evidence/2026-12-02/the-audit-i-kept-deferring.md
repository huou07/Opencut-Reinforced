# The audit I kept deferring

**Date:** 2026-12-02
**Question:** how many places in the shipping code build a temp path, and does each one remove it?

I deferred this three times, and each report said so in the same words: *"I have not audited the
89 remaining `std::env::temp_dir()` uses."* The number came from a `grep` and meant nothing — it
counted fixtures, product paths, and comments about both.

## Four measurements, three of them wrong

1. **`grep -c` said 89.** It counts every use, including test fixtures and doc comments. No
   answer to the actual question.
2. **A line-range guess said 53.** It treated files under `crates/*/tests/` as shipping code.
   Wrong in the safe direction — it over-reported — but still not the question.
3. **A brace-aware pass said 13.** It recognised `#[cfg(test)]` and nothing else, so nine
   modules gated with `#[cfg(all(test, unix))]` were counted as shipping code. Three of the
   thirteen were tests.
4. **A whole-attribute pass said 8.** Same idea, but buffering an attribute until its closing
   `)]` instead of matching one line. This is the one that answers the question.

The lesson is not "the fourth was right" — it is that the first three produced a number that
LOOKED like an answer, and I used them to defer. A count from a `grep` is not a measurement.

## What the eight are

| File | What it is | Who removes it |
|---|---|---|
| `or_app_bridge/src/api/motion_library.rs` | a render's staging folder | `TransientDirectory`'s `Drop`, on every path including a panic |
| `or_core/src/audio_cleanup.rs` | a decoded WAV for ffmpeg's statistics pass | an explicit remove on every return: success, non-zero exit, spawn failure, timeout |
| `or_ipc/src/server.rs` (4 sites) | the IPC runtime directory itself, plus one diagnostic line that only READS the temp path | `EndpointResources` on a clean exit; the next server start after a signal |
| `or_scratch/src/lib.rs` (2 sites) | `Scratch`, and its doc example | `Scratch`'s `Drop` |

Two of the eight are not paths being built at all: `or_ipc` line 184 formats a diagnostic that
reports the temp path's LENGTH, and line 367 reads the directory to sweep it. They are in the
list because they mention `std::env::temp_dir()` in shipping code and the gate matches on that;
the reason column says what they are.

## The gate

`crates/or_core/tests/temp_paths.rs` walks `crates/`, finds every `std::env::temp_dir()` outside
a `#[cfg(test)]` / `#[test]` item — attributes wrapped over several lines included — and requires
the set of FILES to equal a reviewed list. Adding a shipping temp path is therefore a decision
someone records, not an omission someone discovers in `/tmp`.

**Proven red** by adding an unreviewed path to `crates/or_core/src/application/timeline.rs`:

    left:  [..., "crates/or_core/src/application/timeline.rs", ...]
    right: [...]

## What this does NOT claim

- The gate checks that a file is REVIEWED, not that its removal is CORRECT. The two real defects
  it sits downstream of — the publish path that never mentioned its folder, and the staging
  folder that waited for the happy path — were both in files that would have been on the list.
  A human read the reason column; the gate only insists that a human did.
- It matches one function. A path built with `tempfile::tempdir()` or a `TMPDIR` read would not
  appear. `grep` for those three names finds none today, and nothing enforces that tomorrow.

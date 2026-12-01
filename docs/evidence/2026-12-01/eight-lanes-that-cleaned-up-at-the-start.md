# Eight lanes that cleaned up at the start

**Date:** 2026-12-01
**Defect:** eight `or_tools` lanes created a temp folder and removed it only BEFORE creating it.

## What it looked like

Every one of them read

    let root = std::env::temp_dir().join(format!("or-process-{}-run", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    ...

The remove is on the LEFT of the folder's life. It guards against a stale folder from a previous
run — which is a real need, because the name is keyed on `process::id()` and two runs in one
process share it — and it does nothing at all about the folder this run leaves behind.

`docs/reference/testing.md` already names this pattern: *`remove_dir_all` BEFORE creating is not
cleanup*. The file also has a helper that does it correctly, `fn scratch_directory(name) ->
or_scratch::Scratch`, whose own comment records the history: it earned its uniqueness the hard
way and still left every folder behind, which is part of how this host's 7.7 GB tmpfs filled.

The eight lanes simply predated the helper, or were written by copying a neighbour that predated
it.

## Why it did not show up as litter when measured

Running one of them and looking at `/tmp` showed **zero** folders — because several of these
lanes start with

    if probe(tool("ffmpeg")).state != ToolState::Ready { return; }

and `start_in` refuses to create anything until it has probed the tool. So the folder is only
made on some paths, and a lane that early-returns never makes it. **A leak measured on the happy
path of one lane is not a measurement of the file.**

## The fix

All eight use `scratch_directory(...)`. The six trailing `let _ = fs::remove_dir_all(&root);`
lines were then deleted rather than kept: with a guard they are redundant, and being placed after
the assertions they are exactly the ones a panic skips. One cleanup rule, one place.

## What this does NOT claim

- No lane enforces this, the same limit as the IPC lane: a future edit that hand-builds
  `temp_dir().join(...)` would pass every test. The defence is the helper and the testing rule.
- `89` further `std::env::temp_dir()` uses remain across `crates/`. Each needs reading before it
  can be called a leak or a deliberate path — this change did not audit them.

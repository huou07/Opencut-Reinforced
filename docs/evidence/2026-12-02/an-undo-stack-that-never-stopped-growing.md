# An undo stack that never stopped growing

**Date:** 2026-12-02
**Defect:** a session's undo history had no bound. A `ChangeSet` carries the DOCUMENT state a gesture
replaced — a whole-track move stores every clip on that track — so a long session grew without limit
and nothing ever released it.

## How it surfaced

I went looking at history because it was the one subsystem I had never probed for a bound, and found
that the answer was "there is none": `SessionHistory` is two `Vec<ChangeSet>` and the only concession
to size was a `try_reserve(1)` that reports `HistoryStorageFailure` when an allocation fails — a
check that fires only after the machine is already out of memory.

Measured on this host with a real session in `/tmp`, one track of 100 text clips, `move-clips` called
on the whole set:

| after | RSS |
|---|---|
| baseline (project loaded) | 32 592 kB |
| 500 renames (cheap gestures) | 35 776 kB |
| 200 clip inserts | 37 928 kB |
| + 50 whole-set moves | 49 408 kB |
| + 250 more | 98 180 kB |
| + 250 more | **146 952 kB** |

**~190 kB per whole-set move, and the line goes up forever.** A person editing for an hour on a
project with a full track would watch the editor's memory climb by hundreds of megabytes for work
they already did.

## Fixed

One constant and one method rather than a check at each of the **forty** push sites:

    const MAX_HISTORY_DEPTH: usize = 500;

    fn push_undo(&mut self, entry: ChangeSet) {
        if self.undo.len() >= MAX_HISTORY_DEPTH { self.undo.remove(0); }
        self.undo.push(entry);
        self.redo.clear();
    }

All forty sites now go through it — `grep -rn "history.undo.push" crates/or_core/src` returns **0**
outside the method itself. 500 is a depth a person can still reason about and a bound the memory can
hold: ~95 MB worst case at 190 kB per expensive gesture, and a rename costs nothing.

**The oldest entry is dropped, not the edit refused**: refusing a real edit to protect an imaginary
undo would be the wrong trade.

Measured again, same probe, 600 whole-set moves on 100 clips: **5 460 kB → 5 960 kB**. The growth is
gone. Undo still works after 600 edits (three undos took a 50-clip track to 47).

## Two bugs I put in while fixing it

1. **Routing the REDO arm through `push_undo` cleared the redo stack.** `push_undo` clears redo —
   right for a NEW edit, wrong when the entry is being redone and everything ahead of it is work the
   person asked for. Caught by `timeline_history_chain_undoes_and_redoes_each_semantic_edit_once`
   failing with `NothingToRedo`. The redo arm is documented in place as deliberately not using it.
2. **The lane's fixture used `add_track`, which sends schema 1 for a schema 2 verb** and answered
   `UnsupportedCommandSchema`. Other lanes get away with it because `timeline.track.add` accepts
   versions 1 AND 2; the second lane needs no track at all and starts from an empty timeline on
   purpose.

Neither was visible by reading the diff. Both came from running.

## Lanes

- `the_undo_stack_keeps_a_bounded_number_of_edits` — 525 renames, then exactly 500 undos succeed,
  and the reachable name is `T24` (the 25 oldest fell out). **Proven red** by deleting the bound:
  `left: 526 / right: 500`.
- `a_bounded_stack_still_undoes_the_edit_that_just_happened` — the bound never eats the entry it
  just recorded. A person's last action is the one they are most likely to take back.

## What this does NOT claim

- **500 is a product decision, not a measurement.** I did not measure what depth people actually use
  or how long they expect undo to reach. It is a bound that makes the growth finite and keeps recent
  work; a different number is a different trade, and nothing here argues for 500 over 300 or 1000.
- The memory per gesture depends entirely on the gesture. A rename is a few bytes; a full-track move
  is the whole track. The 190 kB figure is one shape on one host.
- The bound is on the SESSION's history. Redo is bounded by the same rule, and a project's own file
  carries no history at all (history is never persisted), so closing and reopening resets the depth
  to zero — which is also why an undo can never reach across a session.

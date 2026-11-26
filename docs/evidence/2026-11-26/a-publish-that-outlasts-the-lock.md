# A publish that outlasts the lock

Date: 2026-11-26
Host: Debian 13 (i5-13500T, Intel UHD 770), Rust workspace at `37139ed6` + this
increment; the Windows observations were taken on the same tip.

## The defect, in one sentence

Publishing a finished export over a destination another program held reduced the
failure to `ProjectStorageError::Replace`, so the owner was told

```
STORAGE_FAILURE: project file replacement failed: Access is denied. (os error 5)
```

— a permission problem that was never there, about a project file the export may
never have opened — and the finished render was discarded instead of waiting for a
lock that was letting go.

The save two functions above had already learned this lesson in
`docs/evidence/2026-11-26/a-save-that-outlasts-the-machine.md`. The publish had
not, and the loss is larger: a save costs an edit, a failed publish costs the
whole render.

## What the two paths did

| | save (`atomic_replace_bytes`, then `ProjectFileSession::save`) | publish (`replace_published_file`) |
|---|---|---|
| a held destination | `DestinationBusy` + an 8 s caller-level outlast | `Replace` + nothing above the 267 ms file window |
| the message | "the file is open in another program…" | "replacement failed: Access is denied. (os error 5)" |
| a finished render behind it | (not applicable) | discarded |
| a directory destination | `Replace`, deliberately | `Replace`, by luck |

Both call the same `replace_file`, against the same `MoveFileExW`, on the same
machine. They disagreed about what its failure meant, which is the whole defect:
one decision made twice, and only one of the two copies had been taught.

## The fix

- `replace_failure(destination, error)` — one function, both paths. `Replace`
  only for a destination that is a directory or a non-transient OS code.
- `outlast_busy_rename(attempt, classify, outlast, backoff)` — one loop. The
  wait is DERIVED from the classification (`matches!(failure, DestinationBusy`)`)
  rather than decided beside it, because the first shape had a separate `is_held`
  predicate and dropping it changed nothing observable: a caller that decides
  twice can lose the second answer and still pass every lane.
- `DESTINATION_OUTLAST` / `DESTINATION_OUTLAST_BACKOFF` — the save's 8 000 ms and
  50 ms, renamed from `SAVE_OUTLAST*` because two callers now spend them. One
  number, because a save and a publish wait on the same operation against the
  same lock on the same machine; two would be two guesses free to drift apart.
- **ONE publish entry point.** `replace_published_file` always outlasts;
  `replace_published_file_outlasting` existed for a few minutes and was removed.
  A second entry point is a place where the choice can be made wrongly again, and
  the fast form is exactly what an export must not pick.
- The busy sentence no longer says "project file": *"the file is open in another
  program; close it and try again"*.
- The image-sequence writer renames a FOLDER. A held destination there is
  temporary by definition, so it classifies with `destination_is_busy` and skips
  the directory exemption a file publish needs.

## What the lanes assert

`crates/or_core/src/project_storage.rs`:

- `the_shipped_publish_spends_the_measured_budget` — drives the REAL entry point
  (a rename that lands, so nothing is held) and reads back the budget the loop
  was given. This lane exists because an earlier shape could not fail: every
  other lane drove the loop directly, so a call site passing `Duration::ZERO`
  restored the old fail-fast behaviour and all of them stayed green.
- `a_publish_outlasts_a_destination_another_program_holds` — refusals on attempts
  one and two, published on three.
- `a_publish_that_never_lands_names_the_lock` — the class is `DestinationBusy`,
  more than one attempt was made, and the sentence names the lock and does not
  say "project file".
- `a_publish_failure_that_waiting_cannot_fix_is_reported_at_once` — a
  non-transient code is attempted exactly once.
- `a_publish_over_a_directory_is_not_called_a_busy_file` — the exemption holds.
- `a_publish_is_given_a_budget_that_beats_the_measured_stall` — the budget beats
  2 × 3 688 ms, and a zero budget means one attempt and no wait.

## Mutants, each restored afterwards

| mutant | result |
|---|---|
| map every publish failure to `Replace` (the shipped defect) | `a_publish_outlasts…`, `a_publish_that_never_lands…` **red** |
| drop the directory exemption in `replace_failure` | `a_publish_over_a_directory…` **red** |
| revert the busy sentence to "project file … close it and save again" | `a_publish_that_never_lands…` **red** |
| invert the retry condition | `a_publish_that_never_lands…`, `a_publish_failure_that_waiting…` and the directory lane **red** |
| `DESTINATION_OUTLAST` shrunk to zero | 4 lanes **red** across `or_core` |
| call site passes `Duration::ZERO` | **SURVIVED** until `the_shipped_publish_spends_the_measured_budget` existed — then **red** |
| separate `is_held` predicate, dropped | **SURVIVED**, which is why the predicate was removed and the wait now derives from the classification |
| revert the per-platform busy codes to a bare `Some(5) \| Some(32)` | `the_busy_codes_belong_to_this_platform` **red** on Linux |

## Numbers

The budget and the measurement are the save's, not new ones: a Windows host held
a project file un-replaceable for **3.688 s** against a 267 ms file window
(`docs/evidence/2026-11-26/a-save-that-outlasts-the-machine.md`). This increment
adds no new measurement — it makes the already-measured stall apply to the caller
whose loss is largest. The cost of the change on the honest path is **0 ms**: the
outlast loop sleeps only after a failed rename, so an uncontended publish takes
one attempt exactly as before.

## The second defect this increment found in itself

The busy predicate matched `Some(5) | Some(32)` on every platform, and its own
doc claimed it "answers false" off Windows. It did not:

```
$ rustc probe.rs && ./probe
raw_os_error=5 kind=Uncategorized busy_predicate=true
raw_os_error=32 kind=BrokenPipe busy_predicate=true
```

On Linux those numbers are `EIO` and `EPIPE`. A rename that fails that way is
broken, not blocked, so the publish would have slept its full eight seconds and
then told the owner another program was holding their export. The codes are now a
per-platform table — `&[5, 32]` on Windows, empty everywhere else — and
`the_busy_codes_belong_to_this_platform` asserts both arms under `cfg`.

The lanes felt it too: three of them drove the loop with `is_busy_replace_error`,
so they had been borrowing Windows codes to mean "held" on a host where that is a
fiction. They now supply an explicit `held` classifier, and only the new
platform lane asks what a real code means.

## What this does NOT establish

- It is not a new measurement of Windows publishing; the 3.688 s figure is
  inherited from the save's instrumentation and the same machine behaviour.
- A portable lane cannot hold a real file on Windows, so the waiting is proven on
  the loop and the budget on the shipped call site, in two halves rather than one
  end-to-end run.
- A cancelled export that has already published is unaffected: this changes what
  happens BEFORE the publish, not the commit flag.
- It does not make publishing asynchronous. A publish that waits 8 s still blocks
  the job's own thread, which is the job the person can see and cancel.

# A render that keeps itself current

Date: 2026-11-29

## What was missing, and what was deliberately not built

Row 142's own note said "nothing re-renders or re-imports automatically — the ledger
REPORTS, and a stale row offers a render rather than taking one". The first half of that
is a design limit worth keeping: a file that rewrites itself because *something* moved
is a change nobody agreed to.

The second half is the gap. A person working in two windows — a scene in one, the
timeline in the other — wanted to say once, "and when I save it, re-render", and there
was no way to say it. Every pass meant pressing a play control on a row that was
already a complaint.

So the flag is a **declaration, not a daemon**:

- `CompositionLink.auto_refresh` is a bool in `compositions.json`. Absent reads as
  false; false writes **no key**, so a ledger this build touches does not grow a field
  for every row nobody watches.
- Nothing is started. No thread, no watcher, no subprocess. What the flag changes is
  what a surface that is *already looking at the folder* does.
- Exactly ONE surface renders on it: `or composition refresh --auto`, through
  `CompositionLedger::auto_refresh_candidates`. The window's poll re-reads the LIST, so
  a watched row that went stale is drawn as stale and its own render control is what
  starts a render there — a two-second timer that could begin an encode would be a
  writer nobody is watching, which is the thing this flag exists NOT to be.

## The exclusions are the design

| Excluded | Why |
|---|---|
| A link nobody asked to watch | the whole difference between "keeps up" and "rewrites itself" |
| A link whose source is **missing** | it needs a person to find the file; a sweep would fail on every pass until they did |
| A link whose clip is **detached** | the source is fine and the render would land nowhere |
| A link already **current** | an unchanged folder costs the walk and nothing else |

Candidates come back **ordered by id**, so two runs over one folder ask in the same
order and a failure report is comparable between them.

## The flag belongs to the person, not to the last write

A refresh re-records a link. If re-recording reset the flag, watching a render would
survive exactly until the first time it was useful — it would render once and stop
watching. So `or composition record` carries the existing flag forward unless `--watch`
or `--unwatch` says otherwise, and asking for both at once is refused rather than
resolved by picking one.

## Proven red

| Sabotage | Lane | Observed |
|---|---|---|
| Drop the watch filter | `a_watch_reaches_a_render_whose_source_moved_and_nothing_else` | two candidates where one was expected |
| Drop the stale filter | same lane | three candidates where one was expected |
| Clear the flag on a re-record | `a_watched_composition_says_so_and_only_it_is_swept` | `a re-record must not silently stop watching a render` |
| Unwire the row's bell | `a render can be asked to keep itself current from its row` | `Found 0 widgets with key [composition-watch-link-watchable]` |

Each was reverted from a copy of the file before the suite was run again.

## What this does NOT claim

- **No daemon.** A watched render whose folder nobody opens is not re-rendered. The
  panel polls only while the Levels tool is open, and `--auto` is a command somebody
  runs. There is no scheduler, and adding one is a separate decision with its own
  failure modes (a background writer, a lock, a person who did not expect a file to
  change).
- **No progress or cancel.** A sweep runs its renders in order and reports as a batch;
  the row's play control still has neither, and that is recorded in the row already.
- **No watch on imported modules.** A dependency is a file the *scene* names, so a code
  artefact's imports stay invisible, exactly as R25 recorded.

## One flake, recorded rather than retried into silence

The first full `cargo test --workspace` of this increment exited 101 with
`process didn't exit successfully: .../or_render-39ee43fe7f6fd497 (signal: 11, SIGSEGV:
invalid memory reference)` after 1760 tests had passed and none had failed. Re-running
`cargo test -p or_render --lib` alone gave `136 passed; 0 failed; 1 ignored`, and the
full workspace was then green.

This is the known GPU-device flake on this host: `crates/or_render/tests/support/mod.rs`
keeps ONE device per test binary through a `OnceLock` precisely because per-lane devices
crashed roughly one run in ten, and the crash here is in the same package. It is
recorded because a suite that loses a binary looks exactly like a suite that passed, and
the difference is only visible in the exit code.

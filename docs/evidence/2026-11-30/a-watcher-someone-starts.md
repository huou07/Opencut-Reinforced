# A watcher someone starts

Date: 2026-11-30
Host: Debian 13, pinned FFmpeg 8.1.3.

## Why row 183 stayed PARTIAL

The row had said for weeks: *"nothing re-renders or re-imports on its own — the ledger REPORTS, and a
stale row offers a render rather than taking one."* Everything else about it shipped: the flag
(`CompositionLink.auto_refresh`), the candidate filter
(`CompositionLedger::auto_refresh_candidates`), the sweep (`refresh --auto`), the two-second window
poll, transitive import watching, and whole-file delivery reuse.

The gap was real and its refusal was right: **a render must not begin because a timer fired inside a
window**, since a writer nobody is watching is worse than a stale row. What that argument does not
cover is a process a person STARTED — which is a thing they can see, stop and schedule.

## What shipped

`or composition serve --project P --attach D [--interval SECONDS] [--once]`

* Re-runs `refresh --auto` on a cadence (two seconds by default, matching the window's poll so a
  person sees the file change about when they see the row go stale).
* **Re-enters this binary** rather than re-implementing the sweep, so the render still goes through
  the one handshake that has the attached encoder.
* Reads a FRESH ledger each sweep, so a link recorded while the watcher slept is visible without a
  restart — an in-memory copy would also disagree with the file after any outside edit, which is
  the exact situation the verb exists for.
* `--once` for a cron entry or a systemd unit: one sweep and an exit code instead of a loop.
* Narrates only a sweep that RENDERED. A daemon printing a line every two seconds is a daemon
  nobody leaves running.

## The defect its first version had

The first `--once` parsed whatever came back and read a missing `refreshed` as zero:

```
$ or composition serve --project p.orproj --attach nowhere.json --once
No watched render needed one.
```

— a watcher quietly doing nothing while the person believed it was watching. A sweep that **failed**
is not a sweep that **found nothing**, and the child's own sentence is now passed through:

```
$ or composition serve --project p.orproj --attach nowhere.json --once
a sweep failed on pass 1 after 0 render(s): local IPC endpoint is unavailable
```

The lane `a_watcher_runs_a_sweep_and_reports_one_that_could_not_run` asserts both halves: a bad
attach REFUSES and says `a sweep failed`, does NOT say `No watched render needed one`, and leaves
the link `stale` and still watched.

## Verified by running it

On a scratch project with one watched link whose source had moved, and a real attached session:

```
$ or composition serve --project p.orproj --attach s.json --once --json
{ "interval_seconds": 2, "rendered": 1, "sweeps": 1 }
```

The render went through the same materialiser a manual `refresh --id` uses, and the row re-recorded
itself.

## What is NOT claimed

The window still does not render on its timer, and should not. The watcher is a process, not a
daemon installed by the app: nothing starts it, nothing restarts it, and a machine with nobody
logged in re-renders nothing. A row whose render fails leaves the ledger untouched, so the next
sweep tries again and says so again rather than recording a write that did not happen.

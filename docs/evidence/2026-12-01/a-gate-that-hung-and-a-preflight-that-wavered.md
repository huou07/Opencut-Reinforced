# A gate that hung, and a preflight that wavered

**Date:** 2026-12-01
**Affects:** `scripts/acceptance.sh` (the Flutter widget lane), `scripts/run_linux_ui_preflight.py`
(the bounded Linux UI lane).

## The hang

The acceptance gate stopped making progress in the widget lane and stayed there. It was not
the suite:

| `flutter test` concurrency | wall clock | result |
|---|---|---|
| `--concurrency=1` | 152 s | 1 123 passed / 6 skipped |
| `--concurrency=8` | 78 s | 1 123 passed / 6 skipped |
| default (one engine per core, 20 here) | never finishes | no `flutter_tester` ever starts |

Each engine is a whole Flutter runner, and 20 of them do not fit in this host's 15 GB. The
process sat in `futex_do_wait` with 13 open pipes and no runner.

**The pin is a fix AND a 2x speedup.** Eight is what fits; a smaller host should use less.

## What the hang taught about orphans

While looking for the cause I found **three runs from two days earlier still alive**
(206 000 s each), each one a `flutter test | tail -N` whose pipeline never drained, and each
one still holding the SDK cache lock. A command piped into `tail -N` blocks until the
pipeline drains, and a run killed by `timeout` can leave that pipeline open forever. Three
commands started as background jobs on 2026-11-29 were still holding the lock on 2026-12-01.

That is why the next run after them could not start a tester at all.

## The preflight that wavered

`run_linux_ui_preflight.py` refused twice with `BLOCKED: require 6 GiB available RAM` and
passed on the third attempt with **7.47 GiB** available. It is not flaky: the host genuinely
drifts across the threshold, because the observed value is `MemAvailable` and other work on
the machine moves it. The gate is right to refuse — the lane rewrites the toolchain manifest
and must be attributable — and `UNVERIFIED` is the right verdict rather than a failure.

Run directly, the preflight passes: `00:08 +1: All tests passed!`, `exit=0`.

## What is recorded rather than claimed

The concurrency pin is a product-adjacent fix with a measurement behind it. The preflight's
UNVERIFIED reads are a HOST condition, not a defect, and are left as UNVERIFIED rather than
being retried until they go green — a gate that reports what it saw is worth more than one
that reports what it hoped for.

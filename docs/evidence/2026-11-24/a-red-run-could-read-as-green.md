# A red run could read as green

**Observed.** On 2026-11-24 the full local acceptance gate finished with

```
== Bounded Linux UI preflight (native editor journey under Xvfb) ==
RESULT: FAIL (exit 1) — Bounded Linux UI preflight
...
PROJECT_ACCEPTANCE=FAIL — 0 check(s) failed:
```

and wrote `.hub/gate-report.json` with `"covered_gates": ["source-integrity"]` —
the same value a clean run produces. Three surfaces disagreed with the lane that
had just failed, and two of them are the ones a reader trusts.

**Expected.** A gate that fails must name the lane that failed, in the summary it
prints and in the report it writes. A machine-readable report whose only failure
signal is a console line is not machine-readable.

**Cause.** `scripts/acceptance.sh` tracked failures in two variables: the `failed`
flag and the `failed_checks` array. Only the shared `run()` helper appended to the
array. Three lanes are hand-written `case` blocks, because each needs to classify
its own exit status before deciding what it means:

| Lane | Why it is hand-written | What it did |
|---|---|---|
| Performance budget (`bench_quality.py`) | exit 3 is UNVERIFIED, not FAIL | `failed=1` with no name |
| Flutter widget tests | exit 0 can still be a host gap (no test line) | `failed=1` with no name |
| Bounded Linux UI preflight | exit 3 is a host precondition, not FAIL | `failed=1` with no name |

So `failed` could be 1 while `failed_checks` was empty. The summary reads
`${#failed_checks[@]}`, which is 0, and `write_gate_report()` never received the
names at all — it only had `not_run` and `covered_gates` to serialise.

**Fixed.** Every failing arm now appends its own name and exit status; the report
gained a `failed` key beside `not_run`; and the summary refuses to phrase a
failure it cannot name — `PROJECT_ACCEPTANCE=FAIL — a lane failed without naming
itself; read the RESULT lines above.` `scripts/test_acceptance_report.py` pins all
three invariants, and `scripts/check-repo.sh` runs it, so the next hand-written
arm cannot reintroduce the shape.

**How the guard was proved.** Reverting one arm in a scratch copy makes the new
test fail with `'failed_checks+=(' not found in ... : a failing lane must append
its own name to failed_checks` (exit 1). Restored, `bash scripts/check-repo.sh`
passes over 1 462 tracked files.

A stress run of the gate with `--timeout 2` (every lane forced to time out)
produced eight named failures and a report whose `failed` array listed all eight,
which is the case that used to read as zero.

## What this does not claim

The gate still does not fail on a host that cannot run a lane; that is what
UNVERIFIED is for, and it stays UNVERIFIED. This page is about the reporting
path, not about the preflight's own host dependency, which is a separate finding:
the lane builds a debug bundle whose bridge links `libavutil.so.60` from a
non-standard prefix and then loads it with no loader path, so a host that does not
export `LD_LIBRARY_PATH` for that prefix fails inside `setUpAll` with
`Failed to load dynamic library 'libor_app_bridge.so': libavutil.so.60: cannot
open shared object file`.

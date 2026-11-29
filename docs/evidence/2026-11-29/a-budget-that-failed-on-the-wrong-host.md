# A budget that failed on the wrong host

Date: 2026-11-29

## What the gate said

`scripts/acceptance.sh` reported:

```
row motion-scene-profile: UNVERIFIED — the prebuilt release motion_scene_profile binary is 877.1 min older than the newest source
```

That is the gate being honest: it refuses to measure with a stale binary. Settling it — which
the row's own `settle` line names — built the binary and produced a **FAIL**:

```
row motion-scene-profile: FAIL — rasterize p50 78.801 ms over 25 frames of 1 authored scene(s)
in a release build (budget p50 60.0 ms; baseline 27.600 ms on 2026-11-17)
```

A 2.85× regression, in the very row that exists to catch one. The row was added after a 3.4×
regression once passed a 250 ms ceiling for two days, so this looked exactly like the failure
it was built to prevent.

## What it actually was

The first step was NOT to change the code. It was to ask whether the number was a regression
at all.

1. **Repeat.** Four consecutive runs: 78.801, 78.562, 80.350, 79.718 ms. Not noise.
2. **Per-kind breakdown.** `per_kind_p50_ms=arrow:0.502,ellipse:0.801,rectangle:53.235,text:12.519`
   — rectangles are 53 of 78 ms, so if this were a regression it would be in the rectangle
   fill.
3. **Read the diff since the baseline.** `3077facf..HEAD` touches `crates/or_render/src/motion.rs`
   by **82 lines, all additive**: a `Canvas::height_pixels` accessor, `pub(crate)` on two
   helpers, a `MotionNodeKind::Path` arm that dispatches to `motion_path`, and `decode_png`.
   The rectangle fill loop is untouched.
4. **Measure the baseline commit itself.** `git worktree add /tmp/or-baseline 3077facf` and run
   the lane there: **`rasterize_p50_ms=78.325`**, `rectangle:53.177`. The number the commit
   before the baseline's own date produces on this host is the same 78 ms.
5. **Read where 27.6 came from.** `docs/evidence/2026-11-17/motion-render-profile.md:303`: "27.6 ms
   on the in-tree scene … this round only ran the **macOS** host".

So the 60 ms budget is a macOS figure, this row measures the CPU rasteriser directly, and the
Debian host is 2.8× slower at it. The gate failed on a host it had never been calibrated on —
for a reason that had nothing to do with the change under test.

## The fix, in the mechanism that already existed

`scripts/bench_quality.py` already supported per-host overrides — `row_threshold` reads
`{key}_by_host` and its doc comment explains exactly this case. The row now carries:

```python
"threshold_p50_ms": 60.0,                                  # the macOS calibration
"threshold_p50_ms_by_host": {"Linux": 157.0},               # this host
"baseline": {"date": "2026-11-17", "p50_ms": 27.6, "p95_ms": 29.1},
"baseline_by_host": {"Linux": {"date": "2026-11-29", "p50_ms": 78.2, "p95_ms": 80.4}},
```

and the verdict line now prints **the baseline this host's budget was set from**:

```
row motion-scene-profile: PASS — rasterize p50 77.878 ms over 25 frames of 1 authored scene(s)
in a release build (budget p50 157.0 ms on Linux; baseline 78.200 ms on 2026-11-29)
```

Printing the macOS baseline beside a Linux verdict would make a passing row look like a
regression and a failing one look like an unexplained mystery, which is the opposite of what a
budget is for.

## Why 157 and not 175

The row's own comment states its purpose: "a red signal on a 2x move". The first figure chosen
was 2.17× (175 ms), which is **wrong for that purpose** — a clean doubling of 78.2 is 156.4, and
156.4 slips under a 175 budget. The budget is therefore 2.0× the measurement:

| measured | verdict |
|---|---|
| 78.1 (today) | PASS |
| 100.0 | PASS |
| 156.4 (a doubling) | PASS — the last value that may |
| 158.0 | FAIL |

So the row on this host now catches a doubling and not a host difference, which is what its
comment always said it was for.

## What this teaches

- **A per-host cost measured on one host is a number, not a budget.** The 2026-11-17 page knew
  this — it kept the 250 ms ceiling rather than tightening it, for exactly this reason — and
  then introduced a tighter row with a single-host figure anyway. The lesson was written down
  and not applied one paragraph later.
- **The stale-binary guard is a feature.** This row read UNVERIFIED for three acceptance runs.
  Nothing was hidden; the gate simply would not measure with a binary older than the source,
  and settling it is what surfaced the problem.
- **Check the baseline commit before blaming the diff.** `git worktree` plus one lane run turned
  "a 2.85× regression" into "a budget from another machine" in about four minutes, and it cost
  a compile. Chasing the rectangle fill would have cost the rest of the session and found
  nothing.

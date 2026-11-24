# Two lanes had been red for months, and nobody had run them

*2026-11-24. The first full `bash scripts/acceptance.sh` on this host after the
repository moved to the Debian box returned
`PROJECT_ACCEPTANCE=FAIL — 2 check(s) failed`. Both failures were real, both
were confirmed on macOS as well, and neither was introduced by the work in
flight. Both lanes are cheap. They were red because the gate that runs them had
not been run end to end on either machine since the checks landed.*

## The two failures

| lane | verdict | reason |
|---|---|---|
| Lock files resolve without a write | FAIL, exit 101 | `tools/ffmpeg-link-probe/Cargo.lock` no longer matched its manifest |
| Dart formatting | FAIL, exit 1 | `dart format --output=none --set-exit-if-changed .` reported 41 of 259 files changed |

Everything else in the run was PASS or a named UNVERIFIED: repository hygiene,
Rust formatting, clippy, core/CLI tests, bridge/IPC/runtime tests, the four media
lanes against a real FFmpeg 8, Flutter widget tests, and the secret scan. The
performance lane reported UNVERIFIED rather than PASS because
`scripts/bench_quality.py` could not measure a row on this host, which is the
distinction that lane exists to make.

## The lock was stale, and the reason is traceable

`scripts/check-locks.sh` walks every committed `Cargo.toml` that also has a
committed lock and asks cargo to resolve it without writing:

```
cargo metadata --locked --offline --format-version 1 --manifest-path <m>/Cargo.toml
```

The link probe's lock answered:

```
error: cannot update the lock file .../tools/ffmpeg-link-probe/Cargo.lock
because --locked was passed to prevent this
```

The probe is the tiny crate that proves the FFmpeg bindings actually link, so it
depends on `or_media` by path. `2aecb8a4` ("feat(export): a folder of numbered
PNGs, and a lane that proved nothing") added `png = "=0.17.16"` to
`crates/or_media/Cargo.toml` and refreshed the root lock. The probe's lock was
never regenerated, so it still described the old dependency set:

| package | root lock | probe lock, before |
|---|---|---|
| `or_media` dependencies | ffmpeg-the-third, or_core, or_runtime, **png 0.17.16**, resvg, serde_json | ffmpeg-the-third, or_core, or_runtime, resvg, serde_json |
| `crc32fast` | 1.5.3 | 1.5.5 |
| `flate2` | 1.1.10 | 1.1.11 |

Those two version pairs are not noise: the probe's lock named crate versions that
this machine's registry cache does not hold, which is why the offline resolve
failed and why a network resolve would have "fixed" it by inventing a third set
of versions. Regenerating offline was therefore the only honest repair — it took
the versions the cache actually has, which are the root lock's:

```
cd tools/ffmpeg-link-probe && cargo generate-lockfile --offline
```

That produced 35 insertions and 15 deletions over one file, ten of them version
lines, and added the two packages the new dependency graph needs: `png`, which
`or_media` asks for at exactly 0.17.16, and `bitflags` 1.3.2, which that version
of `png` asks for. The probe's lock now carries `png` twice — 0.17.16 for
`or_media` and 0.18.1 for `tiny-skia` under `resvg` — the same way the root lock
does; a probe lock that mentioned it once would be describing a different graph. `bash scripts/check-locks.sh` then printed
`lock files resolve without a write: 2 workspaces` and exited 0.

## The formatting drift is not the toolchain

The obvious explanation for 41 changed files is a Dart version bump, and it is
wrong. This host runs Dart 3.13.5 (Flutter 3.47.7 stable, revision `abaf9c5237`);
the Mac runs Dart 3.13.4. Both report exactly `Formatted 259 files (41 changed)`,
and `apps/or_app/pubspec.yaml` has said `sdk: ^3.13.4` throughout — a constraint
that predates the drift.

A `git bisect` run over `b7510cfb..afe3b271` named `b95c3739` as the first bad
commit, and that verdict is an artifact of where the bisect started: the commit
before it is equally red. Measured directly, one commit at a time, with the same
Dart on the same host:

| revision | files changed by `dart format` |
|---|---|
| `118fe99d` | 2 of 213 |
| `b7510cfb` | 14 of 234 |
| `b95c3739` | 14 of 234 |
| `afe3b271` | 41 of 259 |
| `f3316127` | 41 of 259 |

So the lane has been drifting red for weeks and growing: a file that is edited
after it has drifted stays drifted, and each round of feature work adds to the
count. The gate that runs it was never run locally, and it is not the source
gate — `scripts/acceptance.sh:167` runs it, `.github/workflows/platform-verification.yml:229`
runs it in the hosted lane, and `scripts/check-repo.sh` does not run it at all.
That is why every credible "the gates are green" statement in the last month was
true about the source gate and silent about this one.

The diffs themselves are pure layout and touch no behavior: a parameter list long
enough to trip the 80-column rule gets split one-per-line, a nested list literal
gets exploded, and an `expect(find.byKey(ValueKey('inspector-effect-row-$blur')),
findsOneWidget)` that fits on one line gets collapsed onto it. They fall in
`test/` (21 files), `lib/` (18) and `integration_test/` (2). `dart format .` was
applied; the re-check reports `Formatted 259 files (0 changed)` and
`flutter test --no-pub` afterwards is **905 passed, 6 skipped** — the same counts
as before the reformat, which is the evidence that formatting changed nothing
observable.

## The lesson worth keeping

`118fe99d` and `b7510cfb` were both recorded as three-host green. What was green
on those dates was the source gate plus whatever Rust and Flutter lanes the person
happened to run; the acceptance script — the thing that runs the whole ladder —
was not part of the measurement. A gate is only as honest as its last execution,
and a lane that nobody runs does not become green by being written down.

The three remaining UNVERIFIED rows in that acceptance run (performance budget,
and the hosted-authority lanes: render, audio, AI, whisper, platform
verification, release gate, packaging) are unchanged by this finding and stay
UNVERIFIED. One of them, the performance budget, is a host limitation rather than
an authority deferral and is recorded as such in `.hub/gate-report.json`.

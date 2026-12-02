# The binary that measured last week

**Date:** 2026-12-02
**Defect:** `scripts/acceptance_full_production.sh` — the end-to-end builder named in
`docs/reference/tooling.md` as proving "one project holds every pillar" — measured a **five-day-old
release binary** and reported a product failure that was not one.

## The chain

    $ bash scripts/acceptance_full_production.sh
    panicked: project opens: ProjectFileSessionError { code: StorageFailure,
      detail: "project document is invalid: project schema version 17 is not supported" }

The product writes and reads schema 17 perfectly well; `or project create` followed by
`or project summary` in the same tree round-trips. What produced the message was
`scripts/acceptance_audio_export.sh`, which picks the newest `target/release/deps/or_app_bridge-*`
and runs `export_project_benchmark` against the project the builder had just written. The binary it
picked was from **2026-11-27**, five days before the change that added schema 17.

`scripts/acceptance_adjustment.py` already has this guard, in a comment that reads as though it were
written about this exact failure:

    # A release binary older than the newest source measures the tree as it was.
    # ... cargo will not rebuild a `--tests` binary nobody asked for, so the check belongs here.

The shell script had no such check. Two scripts in one directory, one guarded and one not, and the
unguarded one is on the path a person runs when they want to know whether the product works.

## What it hid, and what it took to see

With a fresh binary the builder got further and failed again, in
`scripts/acceptance_full_production_check.py`:

    KeyError: 'value'
    if any(effect["kind"] == "saturation" and effect["value"]["amount_milli"] < 50 ...

That checker still read an effect's controls as a per-kind STRUCT. They became a **keyed map** in
schema 14 (`b8a2add8`), the change this session made early and gated everywhere the gate looked. A
Python checker under `scripts/` is not where the gate looks.

So one end-to-end run surfaced **two** stale artefacts, both created by real changes to the product,
both invisible because nothing ran the file.

## Fixed

- `scripts/acceptance_audio_export.sh` refuses a binary older than the newest `.rs` under `crates/`,
  and prints the command that builds one.
- `scripts/acceptance_full_production_check.py` reads `effect["parameters"]["amount_milli"]`, with
  the default `1000` (the neutral saturation) so a stored effect that omits a neutral control is
  read the way the product writes it.

**Verified end to end**: `RESULT: one project holds every pillar, survives a reopen, and one edit
changes only what it touched`, with `features: blend 2, mask 1, transition 3, effects 2, keyframes 2,
gain 4, eq 1, compressor 1`, `media items after reopen: 13`, `captions: 1, edited: 1`, and
`after the edit: last cut differs in 6156524 byte(s), the retitled caption in 49898, an untouched
moment in 0`.

The other four builders were run too, all green: compositing, cinematic, audio, code-video.

## What this does NOT claim

- **Nothing runs these five scripts.** `scripts/acceptance.sh` does not call them, and
  `docs/reference/tooling.md` presents them as the end-to-end answer without saying they are
  manual. That is the cause of this page: a check nobody runs is a check that holds whatever it
  held the last time somebody looked. Adding them to the gate is a separate decision — the
  full-production run takes minutes and needs FFmpeg — and it has not been made.
- The staleness guard now exists in two shell/Python places, written twice. A third builder that
  picks a binary would need a third copy, and nothing enforces that.

## The agreement that was a coincidence

Fixing the scratch leak exposed a second shape of the same problem. `scripts/acceptance_audio_export.sh`
cleaned `/tmp/or-export-bench` at the START and never removed it, so a full-production pass left a
11 MB `project.mkv` behind. The obvious fix — `mktemp -d` plus a `trap`, which is what
`docs/reference/testing.md` prescribes — broke the run:

    cp: cannot stat '/tmp/or-export-bench-jB57rn/project.mkv': No such file or directory

The two halves agreed on a path by **both spelling the literal**. Give one of them a unique
directory and the other writes somewhere else, with no error on its side at all: the shell half
found an empty directory and the copy failed while the export had succeeded.

That is not an agreement, it is a coincidence that held while nobody changed either side. The
product's own rule for this (`docs/reference/testing.md`, "uniqueness is not optional") only works
when the thing that CHOOSES the path and the thing that CONSUMES it are the same program. Here they
are a shell script and a Rust benchmark, so the path has to be a value they pass: `OR_EXPORT_BENCH_DIR`.

- `crates/or_app_bridge/src/preview.rs` gained `fn export_bench_directory()` honouring that variable,
  with the literal as its default, and all three call sites now use it.
- `scripts/acceptance_audio_export.sh` sets it to its `mktemp -d` directory and removes it on exit.

**Verified**: `RESULT: one project holds every pillar, survives a reopen, ...` and
`leftovers after a clean run: 0`, where the same run had left a 11 MB file.

### What this does NOT claim

- Three other scripts still spell the literal `/tmp/or-export-bench`
  (`scripts/acceptance_adjustment.py`, `scripts/acceptance_compositing.py`, `scripts/bench_export.py`).
  They do not leak because each removes what it writes, and they will keep working because the Rust
  default is still that path. Any of them switching to a unique directory would need the same
  variable, and nothing enforces that.
- `OR_EXPORT_BENCH_DIR` is read by the benchmark halves only. It is not a product surface and is not
  documented as one.

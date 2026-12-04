# Three hosts, one revision, measured

Date: 2026-11-18. First measured at `e4ce09c9`, re-measured at **`f3d335a6`** with
the same result on all three hosts — the later commits there are a core module, a
CLI verb and documentation, and the counts below were re-read on each host after
the sync. Branch `main`, nothing pushed — the mission is local only.

This page exists because "the gate is green" has been claimed from one host before,
and the difference between hosts is exactly where a defect lives. Every number
below was read from that host's own runner output, not carried over.

## The gate

| lane | macOS (M5) | Debian (i5-13500T) | Windows (Core 5 120U) |
|---|---|---|---|
| `cargo test --workspace` | 60 binaries, **0 failed** | 60 binaries, **0 failed** | 60 binaries, **0 failed** (`RESULT exit=0`) |
| `flutter test --no-pub` | **709 passed, 0 skipped** | **704 passed, 5 skipped** | **703 passed, 6 skipped** |
| `flutter analyze --no-pub` | clean | clean | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 errors | 0 errors | not run |
| `cargo fmt --all -- --check` | clean | not run | not run |
| `scripts/check-repo.sh` | PASS (1 321 files) | PASS (1 319) | not run |
| `check_doc_links.py` | PASS 336 | PASS 335 | not run |
| `check_doc_routing.py` | PASS 285 | PASS 284 | not run |

The smaller documentation counts on the other hosts are this page and the handoff
edit that came after the sync — not missing files.

At `7be2ea5e` the Flutter counts are **709 macOS / 704 Debian (5 skipped) / 703
Windows (6 skipped)** — the same 6-versus-5 skip difference, and the difference is
the honest one: those lanes are `Platform.isMacOS`/`isWindows`/`isLinux` branches.
They are not lost tests, and the gap is stable across the last four rounds.

## Two failures that were not defects

Both cost real time and both look like a broken tree:

**Debian reported a licence failure.** `scripts/check-repo.sh` →
`licence_audit.py` → `FileNotFoundError: 'cargo'`. The audit shells out to
`cargo metadata`; without `$HOME/.cargo/bin` on `PATH` it cannot, and it reports
the missing metadata as "a third-party crate is outside the licence allowlist".
The message names the wrong cause. With `PATH` set the gate passes 1 316 files.

**Windows failed to build native assets.** `flutter test` answered
`Building native assets failed`, and the log underneath said
`couldn't read …\frb_native_assets_40df2e1b\196c15e30a\target\…\libsqlite3-sys-…\out\bindgen.rs:
The system cannot find the file specified`. A `%TEMP%\frb_native_assets_*`
directory from an earlier run had survived while its generated bindgen output had
not. Removing those directories fixed it. This is the stale-artefact trap the
handoff already names; it is recorded here with the exact path because the next
session will hit it again.

## Two real defects the second and third host found

Neither was visible on macOS, and both were mine:

1. **`mcp.rs` wrote `/tmp/`** — `40f9fe4b`. Two destinations in the MCP lane were
   `"/tmp/or-captions-test.vtt"` and `"/tmp/or-export-test.mp4"`. Both are absolute
   on Unix and **relative on Windows**, so the verb answered
   `INVALID_ARGUMENTS: --destination must be an absolute path` and the lane failed
   for a reason unrelated to what it tests. Fixed by taking the path from the
   test's own scratch directory.
2. **A fake FFmpeg helper was a `/bin/sh` script** — `e4ce09c9`. The export-formats
   lane points `OR_FFMPEG_PATH` at a shell script that answers with a known
   listing; Windows cannot execute one as a program, so the verb correctly
   reported "the helper could not be run" and the lane failed. It is now
   `#[cfg(unix)]` with the reason written in the source, rather than replaced by a
   `.bat` fake that would test a path the product never takes.

3. **A tab title split on the platform's own separator** — `ed0c8955`'s follow-up.
   `ProjectTab.title` used `Platform.pathSeparator`, so on Windows a
   `/`-separated project path was never split and an unnamed tab showed the whole
   path. `flutter test` on macOS passed; the Windows run failed on that one lane.

## What is still not verified on all three hosts

- **No GUI journey ran** in this round on any host. Every UI claim in this range is
  widget-lane verified; the acceptance journeys (`scripts/acceptance_*.py`) were
  not driven.
- **Performance was measured on macOS only** — the MotionScene numbers
  (`motion-render-profile.md`), the export throughput rows
  (`wav-stem-export.md`, `png-sequence-export.md`) and the encode ladder all come
  from the M5. The Debian and Windows hosts carry the documented budgets from
  earlier rounds, which this round did not re-measure.
- **Windows `check-repo.sh` and `clippy` were not run.** Its shell is `cmd.exe` and the gate is a
  bash script; the Linux and macOS runs plus the Rust and Flutter suites on Windows
  are what that host contributes here.

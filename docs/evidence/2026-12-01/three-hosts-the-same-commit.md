# Three hosts, the same commit

**Date:** 2026-12-01
**Commit first verified:** `60c9e68c`; **re-verified after the category fix:** `145d5f3b`

The two remote hosts had been at `a1608674` all session — 1 400-plus commits behind — so
every Linux result was a result about one machine. This records bringing them to HEAD and
running the crate that changed most this stretch.

## What was run

| host | command | result |
|---|---|---|
| Debian (i5-13500T, 20 threads) | `cargo test --workspace` | **2 320 passed / 0 failed** |
| macOS (M5, `~/Projects/or`) | `cargo build --workspace --locked` | exit 0, no errors |
| macOS | `cargo test -p or_motion` | **161 passed / 0 failed** |
| Windows 11 (`C:\Users\hp\src\or-mission`) | `cargo test -p or_motion` | **160 passed / 0 failed** |

`or_motion` is the crate the sequence-node, frame-import and counting work lives in, so it is
the one worth proving on the two platforms whose file systems differ: a directory listing
orders differently, `\` versus `/` behaves differently, and the renumbering at the import is
a file-system operation in every case.

## How the trees were moved

The repository is local-only and has never been pushed, so `git bundle` is the transport:

    git bundle create /tmp/or.bundle main
    scp /tmp/or.bundle <host>:<path>
    git fetch <bundle> main:refs/remotes/bundle/main
    git reset --hard bundle/main

A bundle is the whole history in one file (22.8 MB here), which is smaller than a working
tree and keeps both hosts at a provable commit rather than a copy of one.

## Two PATH facts worth keeping

- **macOS resolves `cargo` twice.** `/opt/homebrew/bin/cargo` exists and works for building,
  but `~/.cargo/bin` holds the rustup shims. With ONLY the Homebrew one on `PATH`,
  `cargo test` fails with `could not execute process 'rustc -vV' (never executed)` — the
  build had no `rustc` to invoke because the shim that chooses a toolchain was not reachable.
  Put `~/.cargo/bin` FIRST.
- **Windows needs the FFmpeg prefix on `LIB`**, not just on `PATH`: the `.lib` import
  libraries sit beside the `.dll`s in this host's build, and `LNK1181: cannot open input file
  'avutil.lib'` is what a `PATH`-only setup produces.

## Re-verified after the category work

The same three commands at `145d5f3b`, after the sequence import learned to classify and after
the field reached the bridge and the Dart controller:

| host | command | result |
|---|---|---|
| Debian | `cargo test --workspace` | **2 324 passed / 0 failed** |
| macOS | `cargo test -p or_motion` | **160 passed / 0 failed** |
| Windows 11 | `cargo test -p or_motion` | **161 passed / 0 failed** |

Flutter on Debian: **1 123 passed / 6 skipped**.

### A harness fact worth recording

One `flutter test` run sat at `+930` for over two hours. The suite was not stuck: the machine
had been suspended, and `timeout` counts wall-clock time, so a 280-second budget expired
while the process was frozen. `test/widget_test.dart` alone passed in 58 s and the full suite
in 75 s once re-run. **A timeout that fires across a suspend measures the machine, not the
code.**

## Re-verified again at `c3cf6372`

After the staging-folder fix, the same three commands again:

| host | command | result |
|---|---|---|
| Debian | `cargo test --workspace` | **2 324 passed / 0 failed** |
| macOS | `cargo build --workspace` | **exit 0** |
| Windows 11 | `cargo test -p or_motion` | **161 passed / 0 failed** |

## What this does NOT claim

- Not a full workspace test on macOS or Windows, only a full workspace BUILD plus `or_motion`
  tests. The remaining crates' suites have not been run on either host this session.
- Not a packaged or installed build on any host.
- Windows still cannot be driven from an SSH session for jobs that outlive the command (see
  `a-rive-that-draws-on-windows.md`); the tests above are inside the session, so they do not
  touch that.

# `or-garbage-clean` — reclaiming OR's own build, cache and temp garbage

**Date:** 2026-12-29
**Host:** Debian 13, `/dev/nvme0n1p2` (452 G)
**Before:** 213 G used, 216 G free (50 %)
**After:** 180 G used, 250 G free (42 %)

## Survey — what was there

All OR checkouts on the host were found by content (`Cargo.toml` workspace +
`crates/or_core/Cargo.toml` + `apps/or_app/pubspec.yaml`): 18 directories — the
main clone, its seven worktrees (three under `Projects/`, `gate-d36`,
`scratch/wtweb`, two `.hub` worktrees), and separate clones under `~/or-build/src`,
`~/or-linux/repo`, `~/or-mission`, `~/or-verify`, `~/or-wt-*`.

| path | size | what it is | disposition |
|---|---|---|---|
| `Projects/OR/target/debug/incremental` | 13.9 GiB | cargo incremental cache | removed |
| `gate-d36/target/debug/incremental` | 3.9 GiB | cargo incremental cache (worktree) | removed |
| `Projects/OR/target/debug/deps` superseded | 4.9 GiB (2223 files) | older `<lane>-<hash>` artifacts | removed |
| `gate-d36/target/debug/deps` superseded | 2.5 GiB (744 files) | older `<lane>-<hash>` artifacts | removed |
| `Projects/OR/apps/or_app/build` | 393.7 MiB | Flutter/CMake output | removed |
| `gate-d36/apps/or_app/build` | 405.0 MiB | Flutter/CMake output | removed |
| `Projects/OR/apps/or_app/.dart_tool/flutter_build` | 297.6 MiB | kernel snapshots | removed |
| `gate-d36/apps/or_app/.dart_tool/flutter_build` | 684.1 MiB | kernel snapshots | removed |
| `Projects/OR/apps/or_app/.dart_tool/hooks_runner` | 4.3 GiB | native-assets build tree | removed (`--deep`) |
| `gate-d36/.../.dart_tool/hooks_runner` | 2.9 GiB | native-assets build tree | removed (`--deep`) |
| `Projects/OR/.../aeh-pub-cache` + gate-d36 | 966.2 MiB | project-local pub cache (re-staged from `~/.pub-cache`) | removed (`--deep`) |
| `~/or-*.bundle`, `~/scratch/or-*.bundle` | 1.1 GiB (91 files) | git transport bundles, every head already in the repo | removed |
| `/tmp/or-muxer-probe` | 0 B | empty probe dir | removed |

Deliberately **kept** — and why:

| kept | size | reason |
|---|---|---|
| `~/or-build` (FFmpeg 8.1.3 prefixes, Flutter SDK, codec notifies, `opt-backup-*`) | 2.6 G | the build environment and the owner's backups; cargo config points here |
| `~/.cargo`, `~/.rustup`, `~/.pub-cache` | 5.1 G | shared toolchain / registry, not OR's |
| `~/.local/share/opencut-reinforced` (`Models` 733M, `speech-runtime` 35M) | 770 M | installed heavy runtimes |
| `~/.local/share/io.github.huou07.or_app` (`agent-workspace` 4.9G, `tts` 301M) | 5.2 G | assistant work + models |
| `~/.or/companions` | 935 M | installed companions |
| `/opt/opencut-reinforced`, running `or_app` (PID 1855977), `/tmp/or-ipc-*` | — | the installed app and the live host |
| `~/OR Projects`, `~/backups`, every `.orproj` | — | user data |
| source trees, `.git`, `docs/`, `AGENTS.md` | — | never touched (allowlist only names build paths) |
| `target/release` | 1.8 G | the acceptance/benchmark profile |
| `target/debug/deps` newest per lane (23.0 G OR + 15.4 G gate) | 38 G | kept by the superseded rule (same as the 2026-12-04 pass) |
| `target/debug/build`, `.fingerprint`, `target/debug/or` | 0.6 G | cargo's build-script state tied to the kept deps |

## `or-garbage-clean` — the tool

`scripts/or-garbage-clean.py`, installed as `~/.local/bin/or-garbage-clean`
(a symlink; `~/.local/bin` is on `~/.bashrc`'s PATH). Flags: `--dry-run`, `--deep`,
`--root PATH` (restrict to a named OR checkout), `--json`, `--quiet`.

Allowlist (only these, only under a verified OR checkout):

- `target/debug/incremental`
- `target/debug/deps` — superseded `<lane>-<16 hex>` copies only, keeping the
  newest per (lane, extension)
- `apps/or_app/build`, `apps/or_app/.dart_tool/flutter_build`
- `--deep`: `apps/or_app/.dart_tool/hooks_runner`, `apps/or_app/.dart_tool/aeh-pub-cache`
- `/tmp` OR entries: dead `or-ipc-*` (socket that does not answer; same rule as
  `or_ipc::server::sweep_dead_runtime_directories`), stale `or-web-assistant`
  pointers (pid not running), and the known OR temp prefixes; `or-bench` and
  live sockets/pointers are left alone
- `~/or-*.bundle` / `~/scratch/or-*.bundle` only when every head is already a
  commit in the repo (`git bundle list-heads` + `git cat-file -e`)

A candidate is a checkout only if it has `Cargo.toml` + `crates/or_core/Cargo.toml`
+ `apps/or_app/pubspec.yaml`; `--root` still has to pass that test. An entry that
does not exist is skipped silently.

## Verification

- `python3 scripts/test_or_garbage_clean.py` — 16 tests: allowlist plan only
  names the build paths; source/docs/`.orproj`/`.git`/`target/release` stay out;
  superseded keeps the newest per lane and nothing else; a live IPC socket is
  kept and a dead one removed; a live assistant pointer is kept and a dead one
  removed; `--dry-run` removes nothing; `--root` restricts to that checkout;
  a path outside the roots is refused.
- `or-garbage-clean --dry-run` → 28.0 GiB planned (default), `--deep` +8.1 GiB.
- `or-garbage-clean` ran for real: 1.1 GiB (bundles + tmp) then
  `or-garbage-clean --deep`: 8.1 GiB (hooks_runner 7.2 GiB + aeh-pub-cache 966
  MiB). The checkout categories (17.8 GiB incremental, 7.4 GiB superseded,
  0.8 GiB flutter build, 1.0 GiB kernel) had already been removed by the first
  version of the test harness: the tests passed `--root` while it still *added*
  to discovery, so the tool's own checkout and its worktrees were in the plan.
  `--root` now restricts (and a test pins that); the totals above are the same
  items the dry-run had named.
- `df -h /` before the survey: 213 G used / 216 G free (50 %); after the runs:
  180 G used / 250 G free (42 %) — 33 G reclaimed (`df -k` after the runs:
  188 451 500 kB used, 261 349 952 kB available).
- `scripts/check-repo.sh` re-stages `apps/or_app/.dart_tool/aeh-pub-cache` on
  every run: `test_android_lane.py` drives `run_android_lane.sh` against the
  real tree's `.dart_tool`. The cleaner was run once more after the gate to
  remove it (486.8 MiB).
- After: `git status --porcelain` shows only this change set (the script, its
  test, the docs and the gate hook), committed together;
  `cargo --version` 1.98.0, `rustc --version` 1.98.0, `flutter --version`
  3.47.5 intact; `/opt/opencut-reinforced` untouched; `or_app --headless-web`
  PID 1855977 still serving 200 on `http://127.0.0.1:8737/api/health` and
  `http://10.8.0.1:8737/api/health`; `~/OR Projects`, `~/backups`,
  `~/or-build/opt-backup-*`, `Models`, `speech-runtime`, `agent-workspace`,
  `tts`, `~/.or/companions` all present.

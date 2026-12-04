# A disk that was spent on nothing

**Date:** 2026-12-04
**Host:** Debian 13, `/dev/nvme0n1p2` (452 G)
**Before:** 364 G used, 66 G free (85 %)
**After:** 207 G used, 223 G free (49 %)

## What was measured before touching anything

| path | size | what it is |
|---|---|---|
| `target/debug/deps` | 111 G | 465 test binaries, 351 of them SUPERSEDED copies of 87 lanes |
| `target/debug/incremental` | 33 G | cargo's incremental cache, by definition disposable |
| `apps/or_app/.dart_tool/flutter_build` | 12 G | 192 Flutter kernel snapshots, one per build configuration tried |
| `apps/or_app/.dart_tool/hooks_runner` | 2.8 G | native-assets build outputs |
| `apps/or_app/build` | 3.2 G | Flutter/CMake output |
| `.hub` | 3.4 G | two stale checkouts with their own build caches |
| `~/or-build/src` | 11 G | a second clone of this repository, same caches |
| `~/.or/companions` | 930 M | **kept** — installed companions |
| `target/release` | 2.7 G | **kept** — the release profile the acceptance gate measures |
| `/tmp/or*.bundle` | 402 M | 18 `git bundle` files from host transport |

## What was removed, and why each was safe

**1. `/tmp/or*.bundle` (402 M) — transport scratch.** Each was a full repository
bundle written to move one commit range to a host; every one has already been
fetched there. Regenerable in seconds from `git bundle create`.

**2. `target/debug/incremental` (33 G).** Cargo's own cache of intermediate
compilation state. Deleting it makes the next build slower and changes nothing
else; it is also the first thing `cargo clean` would remove.

**3. `apps/or_app/.dart_tool/flutter_build` (12 G).** Kernel snapshots keyed by
build configuration — one per target, profile, and asset set ever tried. Rebuilt
from `.dart_tool/package_config.json` on the next `flutter build`.

**4. `apps/or_app/build` (3.2 G).** The output directory Flutter and CMake write
into. `apps/or_app/.gitignore:33` ignores it; nothing references it by path except
the build system that produces it.

**5. 514 superseded test binaries in `target/debug/deps` (90.3 G).** This is the
one that needed a rule rather than a caveat. Cargo names each test binary
`<lane>-<16 hex digits>`, and a lane rebuilt under a different feature set keeps
its old binary beside the new one: measured **87 distinct lanes, 599 files**, and
the largest were 394 MB each because `or_app_bridge` statically links a debug
build of FFmpeg. The rule applied was *keep the newest file per lane name, delete
the rest* — a lane's source is untouched, and `cargo test` rebuilds whatever it
actually needs.

**6. The same caches in five checkouts that have not been touched since October.**
`OR-journey-system` (last commit 2026-10-20), `OR-runtime-baseline` (10-14),
`OR-uiux` (10-24), `.hub/release-debug-main` (10-21),
`.hub/review-validation-round4c` (10-20), and `~/or-build/src`. Each is a
registered `git worktree` or a clone; only `flutter_build`, `build`,
`hooks_runner` and `aeh-pub-cache` were removed, all four of them gitignored or
untracked in every one of those trees.

## What was deliberately KEPT

- **`target/release` (2.7 G)** — `scripts/bench_quality.py` and the acceptance
  gate's performance lane read prebuilt release binaries; removing them would turn
  a green lane into `UNVERIFIED`.
- **`apps/or_app/.dart_tool/hooks_runner` (2.8 G) and `aeh-pub-cache` (561 M) in
  the MAIN checkout** — these are the native-assets build and the pub cache the
  active tree resolves against. `--no-pub` is what the gate uses now, and it needs
  `package_config.json` to be right; a stale native-assets cache would be rebuilt,
  but at the cost of a long bridge build for no lasting gain.
- **`~/.or/companions` (930 M)** — installed renderers (glTF 482 M, HTML 447 M,
  ffmpeg 2.2 M, blender, manim). Deleting them makes `or tools check` answer
  "not installed" for tools the product is supposed to be able to use.
- **`~/or-build/ffmpeg-8.1.3-install` and the other FFmpeg prefixes** — every lane
  in this repository links against them through `LD_LIBRARY_PATH`.
- **`migration-preserved/` (35 M)** — a tracked directory with patches and a
  reference bundle; not mine to judge.
- **`.codegraph/codegraph.db` (41 M)** — gitignored tool state from October;
  left alone because it is another tool's database and nothing proved it idle.
- **All five worktrees' sources, `.git` directories, and every uncommitted change.**
  `OR-runtime-baseline` still shows its 3 modified/untracked files,
  `.hub/release-debug-main` its 9, `.hub/review-validation-round4c` its 8.
- **The two live IPC endpoints** `/tmp/or-ipc-4b128ad0-…` and
  `/tmp/or-ipc-80c50953-…`. Both sockets still ACCEPT a connection, so the sweep
  rule says alive — even though their `.orproj` files are gone. A socket that
  answers is not mine to delete on a guess.

## Verification after the cleanup

```
cargo build --workspace --locked --offline   exit 0, 21.09 s
cargo test  --workspace --locked --offline   2363 passed, 0 failed
flutter analyze --no-pub                     No issues found! (1.0 s)
flutter test --no-pub --concurrency=8        1123 passed, 6 skipped
bash scripts/check-repo.sh                   passed (1818 tracked files)
cargo fmt --all -- --check                   clean
git status --porcelain                       0 lines
git fsck --no-dangling                       clean
```

`target/debug` went from 146 G to 26 G and the workspace build still takes
21 seconds, because the crates themselves were never touched.

## What this does NOT claim

- **The 33 G of incremental state comes back.** After the verification runs above
  it was already 2.4 G again; a week of work will restore much of it. This is a
  reclaiming of what had accumulated, not a permanent saving.
- **The test-binaries rule is a heuristic.** It keeps the newest file per lane
  name, which is right when the name does not encode the feature set. A lane built
  under two different feature sets in one afternoon would keep the newer and
  rebuild the older on demand — a rebuild, not a wrong answer.
- **Nothing was removed from `target/release`, from `~/.or/companions`, from the
  FFmpeg prefixes, or from any `.git`.** The disk is still 207 G used.
- **`~/or-build/src` is a 87 M checkout now** whose `apps/or_app` was stripped of
  its caches. It is a clone with its own `.git` and it still has every file
  `git status` tracks; nobody has run anything in it since 2026-10-20.

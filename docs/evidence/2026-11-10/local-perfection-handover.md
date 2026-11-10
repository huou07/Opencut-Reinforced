# Handover — local-perfection pass, 2026-11-10

Read this file first in the new session, then
`docs/evidence/2026-11-09/local-perfection-checkpoint.md` (the running record) and
`AGENTS.md` (the routing table). Nothing here overrides the owner's instructions;
where they differ, the owner wins.

## 1. Where the work stands

Base of this pass is `50d20202bf` on `main` (`origin/main` still points there).
Everything since is **local only**: no push, no tag, no PR, no release until the
owner says local is perfect.

- Tip: `868a090a`, forty-nine local commits from `3131a8f5`.
- All three hosts are at `868a090a`; the six-lane gate passed on all three at
  `c3f7f85d`, and `check-repo.sh` passed at `868a090a` on all three. The commits
  after the gate revision edit documentation only.
- Missions items 1 (native SVG), 2 (companion UI), 3 (native layer) and 5
  (real-project benchmarks on three hosts) are done with evidence. Item 4 (a
  real-user walk on three hosts) has been run for 19–22 journeys per host; one
  journey is **BLOCKED** on Debian (`local-captions` needs a whisper model that
  is not installed on that host). Item 6 (no release) holds.

## 1b. First ten minutes of a new session

```sh
cd "/Users/meomeo/Documents/vibecode projects/Opencut Reinforced"
git log --oneline -3 && git status --porcelain     # trust this, not any description
git stash list                                     # stash@{0} holds the rejected readback experiment
ssh debian 'cd ~/or-mission && git rev-parse --short HEAD'
ssh win11 'cd C:\Users\hp\src\or-mission && git rev-parse --short HEAD'
```

Then read `docs/evidence/2026-11-09/local-perfection-checkpoint.md` (the running
record, one section per increment and each one names its evidence paths) and
`docs/reference/export-performance.md` (the numbers, the workloads that produced
them, and what was tried and not shipped). If the harness asks for a goal,
create or resume one from the six items above rather than inventing a new scope.

## 1c. The numbers to beat (real project, 9000 frames, 1920x1080, Quality)

| Host | MP4 H.264/AAC | WebM VP9/Opus | WebM Speed | FFV1/PCM |
| --- | --- | --- | --- | --- |
| macOS M5 | 89.9 fps | 13.1 → 10.8* | 14.4 | 8.6 → 9.8 (1.14×) |
| Debian i5-13500T | 77.3 | 13.7 → 17.3 (1.26×) | 15.7 | 14.6 → 18.6 (1.27×) |
| Windows Core 5 120U | 33.3 | 6.3 → 7.0 (1.10×) | 6.7 | 5.9 → 6.7 (1.14×) |

* the macOS WebM pair is not comparable (idle before, loaded after); the
encoder-stage bench is the evidence there. Encoder-only, 600 synthetic frames:
FFV1 1.51× / 1.88× / 1.90× and VP9 3.12× / 2.15× / 2.35× (macOS / Debian /
Windows). Every before/after pair produced **byte-identical** files.

## 2. What is open

1. **The render call, not the encoders.** The export trace now accounts for a
   frame as `wait + encode + audio`, and the writer's wait is the render call.
   macOS: render mean 78.2 ms against a 13.9 ms median; Windows: 126.8 ms mean
   with decode 49.7 ms of it. The next instrument is a timer inside
   `or_render` around the readback and the text rasterisation that
   `render_with_size` performs for 194 text layers — not another guess.
2. **Preview/playback was never measured.** Every number in
   `docs/reference/export-performance.md` is export. A playback budget
   (frame pacing, dropped frames, seek latency) is untouched work.
3. **Debian captions** stay BLOCKED until a model is downloaded on that host
   through the app's own chooser; the app says so honestly, and the runtime
   install now keeps the library links (`049cf733`).
4. **macOS WebM whole-project row** has no fair before/after: the before row ran
   on an idle machine and the after row with Firefox and WindowServer loaded.
   The encoder-stage bench (3.12×) is the evidence there; a same-load A/B would
   close it.
5. **Host state that is not in the repo.** macOS `~/.or/companions` holds
   `ffmpeg`, `lottie` and `gltf` installed through the panel; Debian holds
   `speech-runtime` (46 entries, library links intact after `049cf733`) plus the
   base multilingual whisper model; Windows holds `ffmpeg`, `lottie`, `gltf` and
   `shellcheck.exe` in `C:\Users\hp\bin`. A journey that fails on a fresh
   machine may be missing that state, not a defect — check before "fixing".

Do not re-open what is closed: the glTF and Lottie jobs, the folder install, the
uninstall paths, the caption symlinks and the gate records all have journeys or
tests and are written up in the checkpoint.

## 3. How to work on this repo

1. `git log --oneline -3` and `git status --porcelain` before believing any
   description, including this one.
2. Write the acceptance you can measure before editing code: a number, a journey
   name, a file that must exist afterwards.
3. Reproduce on the real surface. A UI claim needs a journey that prints
   `RESULT: OR_UI=PASS`; an export claim needs `ffprobe` on the produced file; a
   performance claim needs a before/after on the same host, ideally back to back.
4. Fix the cause the evidence names, and say in the commit message why that was
   the cause and what the numbers were.
5. Gate before committing (`scripts/acceptance.sh` runs the whole ladder, or):
   `cargo fmt --all -- --check` · `cargo clippy -q --workspace --all-targets --
   -D warnings` · `cargo test -q -p or_media -p or_core -p or_tools -p or_cli` ·
   `cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub` ·
   `bash scripts/check-repo.sh`. Flutter lanes **must** run inside `apps/or_app`
   or they fail with `Test directory "test" not found`.
6. Commit locally, sync the three hosts, run the gate there too, then update the
   checkpoint and `docs/reference/export-performance.md` when a number moved.
7. Report PASS / FAIL / BLOCKED / UNVERIFIED with the reason and the unverified
   part named. A wrong sentence in the app or the doc is a bug of the same size
   as a wrong number.

## 4. The three machines

| Host | Repo | Notes |
| --- | --- | --- |
| macOS (this machine, `Mac17,3`, Apple M5, 16 GB) | `/Users/meomeo/Documents/vibecode projects/Opencut Reinforced` | FFmpeg bundle at `~/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib` → export `DYLD_FALLBACK_LIBRARY_PATH`. |
| Debian (`ssh debian`, i5-13500T, 20 CPUs, Intel iGPU) | `~/or-mission` | `PATH=$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH` (**not** `$HOME/flutter`), `LD_LIBRARY_PATH`/`FFMPEG_INSTALL_PREFIX=$HOME/or-build/ffmpeg-8.1.3-install`, media `/home/huou07/bench-media/build`, project `/home/huou07/bench-media/13-debian.orproj`. |
| Windows (`ssh win11`, HP Pavilion x360, Core 5 120U — real laptop, `HYPERVISOR_PRESENT` only because VBS is on) | `C:\Users\hp\src\or-mission` | GUI through `schtasks … /IT`; PATH needs Python312, MSVC `…\14.44.35207\bin\Hostx64\x64`, `C:\Users\hp\.cargo\bin`, `C:\orb\flutter\bin`, `C:\msys64\clang64\bin`, `C:\msys64\usr\bin`, `C:\orb\tmp\ffmpeg-8.1.3-install\bin`; `FFMPEG_INSTALL_PREFIX`, `LIBCLANG_PATH=C:\msys64\clang64\bin`, `OR_PYTHON`; `shellcheck.exe` now lives in `C:\Users\hp\bin`. Media `C:\Users\hp\bench-media\build`, project `C:\Users\hp\bench-media\13-win.orproj`. |

Sync a commit to a host:

```sh
git bundle create /tmp/x.bundle HEAD
scp /tmp/x.bundle debian:~/x.bundle          # or win11:C:/Users/hp/x.bundle
ssh debian 'cd ~/or-mission && git fetch ~/x.bundle HEAD && git merge --ff-only FETCH_HEAD'
```

`git bundle` has no `-q` flag (it aborts). On Windows, `dir` the file after every
`scp`: a copy has silently not landed twice in this mission.

## 5. Commands that produced the evidence

UI journeys (the only proof of a user-visible behaviour):

```sh
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-<task> run scripts/ui_scenarios/<name>.json
# Debian: weston headless first
XDG_RUNTIME_DIR=/tmp/xdg-or-$(id -u) weston --backend=headless-backend.so --socket=or-wayland --width=1440 --height=900 --idle-time=0 &
OR_UI_WAYLAND_DISPLAY=or-wayland python3 scripts/or_ui.py --target linux --report-dir /tmp/or-<task> run scripts/ui_scenarios/<name>.json
```

Companion journeys: `companion-tools-catalog.json`, `companion-install-uninstall.json`,
`companion-background-run.json` (FFmpeg → WebM), `companion-lottie-run.json`,
`companion-gltf-run.json`.

Export benchmark (`#[ignore]`d test, prints the prefix `OR_EXPORT_PROJECT`):

```sh
OR_PROJECT_BENCH=/Users/meomeo/Movies/13.orproj OR_PROJECT_BENCH_PROFILE=webm \
OR_PROJECT_BENCH_QUALITY=quality OR_EXPORT_TRACE=1 \
cargo test -q -p or_app_bridge --lib export_project_benchmark -- --ignored --nocapture
```

`OR_PROJECT_BENCH_PROFILE` takes `mp4` / `webm` / `mkv` (the enum names fall
through to MP4 and produce a row that looks valid). Writer-only bench, 600
synthetic frames, 20–40 s and no project needed:

```sh
OR_BENCH_MODE=encode OR_BENCH_FRAMES=600 OR_BENCH_PROFILE=mkv \
cargo test -q -p or_app_bridge --lib export_media_benchmark -- --ignored --nocapture
```

The trace now prints `decode`, `compose`, `resolve`, `encode`, `render`, `wait`,
`audio`, `frame`, `convert` with median, p95, min and **mean**. Quote the mean for
a tail-bound stage and the median for a steady one; the export is tail-bound, so
means are what moved the last round.

Companion tools run out of `~/.or/companions/<id>` (override with
`OR_COMPANION_ROOT`), and the CLI drives the same record the panel writes:

```sh
or tools check lottie
or tools start lottie --input scripts/lottie-render/or-badge.json
or tools status lottie
or tools stop ffmpeg
```

## 6. Traps that cost time (all hit for real)

- **Long runs and `sleep`.** A shell call that sleeps longer than the tool
  timeout is moved to the background and returns immediately, so "sleep 300 then
  read" reads nothing. Poll in ≤55 s steps, or run a watcher
  (`while pgrep -f export_project_benchmark; do sleep 5; done`) as a background
  job and read its output when it reports.
- **Start long runs from a script file** (`nohup bash /tmp/x.sh`), never inline
  over `ssh` — an inline `bash -c` row once produced a log and a process nobody
  could attribute.
- **Windows quoting.** cmd.exe parses first: `|`, parentheses and `$env:` inside
  `ssh win11 '…'` break. Ship a small `.ps1` and run it by path. Logs are UTF-16:
  `scp` then decode locally, or `Get-Content -Encoding utf8`.
- **`schtasks`.** Verify the first line of the new log names the revision; a
  stale log plus an empty `rev=` means the task never started. `/Create … & /Run`
  in one ssh line can silently do nothing.
- **NTFS reports a stale size** for a file that is being written: 0 bytes while
  `WriteTransferCount` climbs. Check the process counters before calling a row
  hung.
- **A thin laptop's thermals change a row by 16%.** Windows MP4 read 313 s right
  after a 22-minute FFV1 row and 270 s on an idle host. Let the machine rest, or
  say which state the number came from.
- **Never run two heavy jobs on one machine** while measuring; and do not compile
  during a measurement.
- **`git checkout -- <path>` is blocked** in this environment; use
  `git stash push -- <path>` to drop changes (and `git stash pop` to restore).
- **`check-repo.sh` on Windows walks 1039 files with `git cat-file`** and takes
  ~15 minutes. Do not kill it mid-walk and call the lane failed; run it alone.
- **Lane scripts latch.** A single `ok=1` variable stays 1 after the first
  failure, so `REPO=1` next to a passing repo check means "an earlier lane
  failed", not "repo failed".
- **Journeys only pass once if they assume first-run state.** `welcome.json`
  remembers the dismissed panel; `library-tour.json` and `library-first-run.json`
  now reopen it through the command palette ("Show the Introduction").
- **`expect` in a journey is an exact label, `wait_label` is a substring and
  `label_regex` is the only place a pattern works**; a long sentence needs
  `label_regex`, and `enter_text` needs `value`, and fixtures must be
  `copy:<path>` or `input:<path>`.
- **Dart must be `dart format`ted** or the release gate refuses the tree.

## 7. What "done" means here

Item 2's bar was: one click installs, a toggle starts and stops it, it runs in the
background, the assistant can drive it through the CLI, it can be removed, and no
one reads a document or types a command. All of that now exists for FFmpeg,
Lottie and glTF, with journeys.

The remaining bar for the mission is the open list in section 2 and the owner's
word that local is perfect. Until then: local commits only.

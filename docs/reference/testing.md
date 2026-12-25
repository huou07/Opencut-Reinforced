# Test Inventory and Strategy

Last reviewed: 2026-11-25

Scope: which layer proves which contract, and where the existing suites live.
Phase-by-phase historical coverage records are in `docs/archive/legacy/TESTING.md`.

## Layers

| Layer | Proves | Lives in |
|---|---|---|
| Rust domain/application unit tests | commands, queries, timeline rules, undo, revision semantics | `crates/or_core/`, `crates/*/tests/` |
| Serialization and command contracts | project round trip, migrations, malformed input, command/query schemas, atomic save, recovery | `crates/or_core/` |
| CLI and agent contracts | discovery, exit codes, JSON shape, headless/attached parity, no secrets in output | `crates/or_cli/tests/` |
| IPC and shared host | protocol, ACLs, one session across bridge and CLI, event order | `crates/or_ipc/tests/` |
| Flutter widget tests | panels, focus, state rendering, accessibility guards | `apps/or_app/test/` |
| Real-app semantic journeys | user journeys through the running app | `scripts/ui_scenarios/` via `scripts/or_ui.py` |
| Render/audio/media integration | exact timing, decode/seek, queue bounds, export output | `crates/or_media/`, `crates/or_render/`, `crates/or_audio/` |
| Packaged and native journeys | app bundle behaviour, FFmpeg packaging, platform integration | GitHub Actions jobs |

Android coverage is currently paused for product work: the Android hermetic
suites still exist and still run in CI, but a local increment can pass
`OR_SKIP_ANDROID=1` to `scripts/check-repo.sh` to leave them out (it prints one
SKIP line saying so). Do not read that as permission to change Android-only
paths without a device run.

## What to run

- Focused first: `cargo test -p <crate>`; escalate to the workspace only when the
  change crosses crates.
- Flutter: `cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub`.
- Flutter on the lab hosts needs its toolchain on `PATH`; neither has it in a
  login shell. The commands that work, and the reason each part is there:

  ```sh
  # Debian: /home/huou07/or-mission
  export PATH="$HOME/.cargo/bin:$PATH"
  cd apps/or_app && flutter pub get && flutter analyze --no-pub && flutter test
  ```

  This host has three Flutter SDKs; **do not pick one by habit**. The tree is
  resolved against whatever `apps/or_app/.dart_tool/package_config.json` names
  (currently `$HOME/.local/share/flutter`, 3.47.7), and a different SDK on `PATH`
  fails with `Can't load Kernel binary: Invalid SDK hash.` then
  `Building native assets failed` and exit 253 — a message that blames the project
  for a `PATH` mistake. `scripts/local_gate.sh` re-points `PATH` at the resolved SDK
  and prints which one it chose; after switching deliberately, run `flutter pub get`
  and delete `apps/or_app/.dart_tool/hooks_runner`.

  ```bat
  :: Windows: C:\Users\hp\src\or-mission (cmd.exe, not bash)
  set PATH=C:\Users\hp\AppData\Local\Programs\Python\Python312;C:\Users\hp\.cargo\bin;C:\orb\flutter\bin;C:\msys64\clang64\bin;C:\msys64\usr\bin;C:\orb\tmp\ffmpeg-8.1.3-install\bin;%PATH%
  set FFMPEG_INSTALL_PREFIX=C:\orb\tmp\ffmpeg-8.1.3-install
  set LIBCLANG_PATH=C:\msys64\clang64\bin\libclang.dll
  cd apps\or_app && flutter pub get && flutter analyze --no-pub && flutter test
  ```

  Three traps. `flutter test` builds `or_app_bridge` through a native-asset hook
  that shells out to `rustup`, so `~/.cargo/bin` must be on `PATH` or the run
  dies with `Building native assets failed` and no test line (the hook's own log
  says `RustBuilder: Ensuring 1.98.0 is installed` last). `flutter pub get`
  must have run on that host once, or `flutter analyze` reports tens of thousands
  of missing-package errors that have nothing to do with the tree — Debian
  reported `26342 issues found` with `Target of URI doesn't exist:
  'package:integration_test/integration_test_driver.dart'` before this step.
  And on Windows the native-asset hook keeps its own cargo target under
  `%LOCALAPPDATA%\Temp\frb_native_assets_*`, which goes stale: the build then
  stops at `Building native assets failed. See the logs for more details.` with
  no test line at all, and `flutter test -v` is what shows the real cause —
  `error: couldn't read …\frb_native_assets_<id>\…\build\libsqlite3-sys-<hash>\out/bindgen.rs:
  The system cannot find the file specified. (os error 2)` followed by
  `error: could not compile libsqlite3-sys (lib)`. Deleting that temp directory
  before the run fixes it; it is a stale cache, never a defect in the tree.
- UI behaviour: run the affected scenario with `scripts/or_ui.py`; add a scenario
  for a new journey. The runner starts the app on an EMPTY host — `sessionStore:
  MemorySessionStore()`, `deliveryMemoryStore: InMemoryDeliveryMemoryStore()`,
  `editorSettingsStore: EditorSettingsStore(loader: …, saver: …)`,
  `recentProjectStore: InMemoryRecentProjectStore()` — because until 2026-12-04 it
  inherited `tabs.json` from `~/.local/share/io.github.huou07.or_app`, so it opened
  inside whatever project the previous scenario left behind. A scenario whose first
  step is `nav-projects` then failed with `no widget matched {key: nav-projects}` and
  the same file passed once `tabs.json` was deleted by hand:
  `scripts/ui_scenarios/missing-media.json` and
  `scripts/ui_scenarios/existing-project-import.json` were both failing for that
  reason alone. `scripts/test_or_ui.py` now asserts each injected store, because a
  runner that inherits host state is not a runner whose verdict means anything. On macOS the harness stages the cached FFmpeg dylibs into the
  debug bundle before launching it, because a plain `flutter build macos --debug`
  links `or_app_bridge` against `@rpath/libavutil.60.dylib` and ships none — the
  launch then fails with `Failed to foreground app; open returned 1`, which names
  the window server and means a missing library. The run log says
  `staged N FFmpeg dylibs into the debug bundle` on every macOS run.
- A scenario that depends on HOST STATE declares it, and the harness refuses rather
  than fails. Four fields, all checked before anything launches:
  `hosts` (`require_supported_host`, a scenario that cannot run on this OS at all — five
  journeys once lacked it and cost the Debian sweep four 60-second timeouts for
  `h264_videotoolbox`, `h264_mf` and `Linh (vi_VN)`, none of which a Linux build can print;
  `test_a_scenario_that_names_one_platforms_hardware_declares_it` in `scripts/test_or_ui.py`
  now requires the declaration whenever a step names one platform's encoder or voice) and
  `requires.companion` — a map from companion tool to `ready` or `missing`, read from
  the built CLI's own `or tools list --json` (`require_companion_state`). The second
  exists because three shipped journeys assert the OPPOSITE of what a working machine
  has: `companion-tools-catalog` and `companion-install-uninstall` assert glTF is
  missing so a Setup button exists, and `companion-lottie-run` starts the Lottie
  renderer's job. On a host with glTF installed they failed at
  `step 19 (expect) not_found: {'key': 'companion-tool-gltf-setup'}` — a true
  statement about the machine, read as a product defect — and the `precondition`
  prose they carried was enforced by nothing. The refusal names the tool, both states
  and the folder: `this scenario needs gltf to be missing, and it is ready in
  /home/huou07/.or/companions`, with `OR_COMPANION_ROOT` in the settle line. The
  harness never installs a companion: `npm i puppeteer-lottie` is 500 MB of host
  mutation, and a verification lane does not change host privileges.
- Three more declared states, all read from the app's own folders and checked before
  the app launches (`scripts/or_ui.py`):
  `requires.speech` — `speech-runtime` or `speech-model`, `installed` or `absent`,
  answered from `<app data>/speech-runtime/.or-speech-install.json` and
  `<app data>/Models/*.model`. `speech-model-manager` asserts a remove control for a
  model it never said had to be downloaded, and fails on any host whose one model is
  not Small — `no widget matched {key: speech-model-remove-whisper-small-multilingual}`;
  `speech-runtime-install` asserts `tools-speech-install`, drawn only while
  `!_canRemoveSpeech && !engineInstalled`. `requires.local_tts` — `voiceover-local`
  narrates through a server on `127.0.0.1:8000` and fails at step 19 waiting for
  `Connected` when none answers; the refusal names
  `python3 scripts/fake_local_tts.py --port 8000`. `requires.provider` — set to `live`
  on `assistant-edit` and `assistant-motion`, whose last steps wait for what a MODEL
  said; they are refused unless `OR_UI_LIVE_PROVIDER=1`, which is what this file
  always said ("run it where a model is configured, not as a regression check") and
  nothing enforced.
- Every runner prints the failing STEP, not the harness. Linux and Windows used to
  answer `the scenario runner exited 1:   Test failed. See exception logs above.` while
  macOS named the step; the transcript already held
  `step 9 (expect_text) not_found no visible text "Choose a file and run…"`. One
  `failure_reason()` now serves all three (`scripts/or_ui.py`), asserted hermetically
  by `scripts/test_or_ui.py`.

## The workspace suite, measured on three hosts at `ad533b7c`

| Host | `cargo test --workspace` | result lines | Flutter lanes |
|---|---|---|---|
| macOS (M5, `flutter 3.47.5`) | **1688 passed, 0 failed** | 66 | 907 passed |
| Debian 13 (i5-13500T) | **0 failed** | 70 | not run this increment |
| Windows 11 (26300.9974) | **0 failed** | 70 | not run this increment |

The result-line count differs between hosts because several crates compile a
different test set per platform (an Android-only or a POSIX-only module is absent
on Windows), so the LINE count and the PASS count are not comparable across hosts.
Compare per-crate counts, and only within one host across commits.

Every Windows run needs `C:\orb\w*.cmd`'s environment: `vcvars64.bat` first, then
`PATH` carrying `C:\msys64\clang64\bin` (for `libclang.dll` — `LIBCLANG_PATH`
alone is not enough, the DLL must be findable at load), `C:\Users\hp\.cargo\bin`
and the FFmpeg `bin` (or the test binaries die with
`exit code: 0xc0000135, STATUS_DLL_NOT_FOUND`). An `ssh`-launched long job is killed
when the shell exits, so a full run goes through
`schtasks /create /tn <name> /tr "C:\orb\w*.cmd" /sc once /st 23:59 /f` then
`schtasks /run`, and the log is read with `findstr /c:"test result"`.

## How to tell a Flutter gate that is building from one that is stuck

Three rounds in a row I read a Windows `flutter test` as hung in dependency resolution.
It was not: the native-assets hook was rebuilding the Rust bridge, which takes minutes
on that host, and `Out-File` writes the log only when the run FINISHES — so a busy gate
and a dead one both look like an empty log file.

What tells them apart, on the host:

```
Get-Process cargo,rustc,clang,link -ErrorAction SilentlyContinue |
  Select-Object ProcessName,Id,CPU | Format-Table -AutoSize
```

A `rustc` gaining CPU means the gate is compiling the bridge and will proceed. An empty
process list with a stale log means it really is dead — kill it, remove
`%LOCALAPPDATA%\Temp\frb_native_assets_*`, and start again.

Two consequences worth keeping:

- **Warm the build before timing anything.** `flutter test --no-pub test/<one file>` runs
  the hook once; after that the full suite is minutes, not tens of minutes.
- **`--no-pub` is safe** once `flutter pub get` has been run on its own: it only skips
  dependency resolution, which is not what makes a run slow here.

## Why the Flutter count differs per host

All three hosts discover the same tests. What differs is how many of them skip,
and the reason is host privilege, not lost assertions. Measured 2026-11-22 at
`6c74204d` by running the lane on each host and reading its own skip lines:

| Host | Discovered | Passed | Skipped | Why |
|---|---|---|---|---|
| macOS | 854 | 854 | 0 | — |
| Debian | 854 | 848 | 6 | `apps/or_app/test/voiceover_service_test.dart:99,131,140,164` and `project_file_picker_test.dart:61` run the macOS `say` and picker, and `workspace_panel_golden_test.dart:154` compares a golden it can only draw with the platform's own text rasterizer |
| Windows | 854 | 847 | 7 | those six, plus `agent_workspace_test.dart:224`, whose subject is a POSIX launcher script |

The same table on 2026-11-15 read 685/685/0, 685/680/5 and 685/679/6. The suite
grew by 169 lanes in a week, and the Windows skip went from six to seven when
`agent_workspace_test.dart` gained its declared POSIX-launcher skip. Every other
lane passes on all three hosts, including the symlink trio: Windows Developer
Mode is present, so `source_path_test.dart:48,63` and `resource_center_test.dart`
(whose skip is a runtime `markTestSkipped`, and so appears neither as a `Skip:`
line nor in the runner's `~` count) all run.

The declared skips, and the one reason a platform must be the one under test:

| Test | Skipped unless |
|---|---|
| `apps/or_app/test/project_file_picker_test.dart:61` | `Platform.isMacOS` (it drives the macOS file picker) |
| `apps/or_app/test/voiceover_service_test.dart:99` | `Platform.isMacOS` (the service runs macOS `say`) |
| `apps/or_app/test/voiceover_service_test.dart:131` | same |
| `apps/or_app/test/voiceover_service_test.dart:140` | same |
| `apps/or_app/test/voiceover_service_test.dart:164` | same |
| `apps/or_app/test/workspace_panel_golden_test.dart:154` | `Platform.isMacOS` (a golden drawn with another rasterizer is a different picture, not a different result) |
| `apps/or_app/test/agent_workspace_test.dart:224` | not `Platform.isWindows` (the test writes and runs a POSIX launcher) |

`apps/or_app/test/source_path_test.dart:48,63` skip conditionally on a probe, not
on a platform: `_symlinkSkipReason` answers `A required privilege is not held by
the client` when the platform will not create a symlink, which is how the same
two lanes become visible on a Windows account without Developer Mode.

The three that only a Windows account without Developer Mode or elevation skips
are `apps/or_app/test/source_path_test.dart:48` and `:63` (declared through
`_symlinkSkipReason`) and `apps/or_app/test/resource_center_test.dart:249`
(a runtime `markTestSkipped`), all reporting
`A required privilege is not held by the client`. They are not in the table above
because the current Windows host has Developer Mode, so all three run.

Two different mechanisms, so two different reporting shapes: a declared `skip:`
is counted by the runner as a passing test whose body never runs (Debian's `~6`),
while a runtime `markTestSkipped` is not (Windows' `~7`). That is why the
runner's two counts differ for the same suite, and why the totals must not be
compared across hosts as if one host's number covered another — the passing count
plus the declared skips is the number that matches.

### One Rust lane needs a real companion, and now says so

`crates/or_cli/tests/commands.rs::the_json_flag_stops_being_ours_at_the_separator`
drives `or tools run node -- script.js --json`, because `or tools run` only runs a
catalog tool and node is the only entry with a generic command line. The gate's PATH
is not the person's: on macOS it has no `/opt/homebrew/bin`, so the lane failed with

    or's own --json must still answer in JSON:

— empty stdout — while the real answer was `Node.js is not ready: node: No such file
or directory (os error 2)`. It now asks the app's own probe first in two steps: `or
tools check node --json` (cheap, and it names the state), then a probe through the
SAME door the lane is about to use — `or tools run node -- <script> --probe` — because
on the macOS gate those two disagree: `check` answers
`{"state": "ready", "version": "24.19.0"}` from the catalog while `run` answers
`Node.js is not ready: node: No such file or directory (os error 2)`, exit 2, because
the gate prepends the rust toolchain and the FFmpeg shims to a PATH with no
`/opt/homebrew/bin`. Either refusal prints its own sentence and returns; a host with
node runs every assertion as before. Same rule as a UI scenario's declared `requires`:
a lane that needs a program says so, rather than failing on a host that never claimed
to have it — and it must ask the door it will actually run.

### The Rust lane differs per host for a second, separate reason

`cargo test --workspace` also counts differently, and the cause is entirely
different from the Flutter one — it is `#[cfg]` on test functions, not the runner's
skip accounting. Measured at the end of this pass by listing every test name on
each host and diffing the sets, not by comparing totals:

| Host | Tests discovered | Passed | Ignored | Source files absent |
|---|---|---|---|---|
| macOS | 1 694 | 1 655 | 39 | — |
| Debian | 1 693 | 1 654 | 39 | 1 Debian-only descriptor test; 2 macOS-only socket-path tests |
| Windows | 1 672 | 1 633 | 39 | 23 Unix-only tests, 2 Windows-only tests |

Re-taken 2026-11-22 at `6c74204d` by passing every `test result:` line through
the same sum, per host: 69 result lines on each, `failed 0` on each, `ignored 39`
on each. The 2026-11-16 table read 1 310/1 275/35, 1 309/1 274/35 and
1 289/1 254/35; the suite grew by 384 and the diff between hosts is unchanged
(21 fewer on Windows, 22 fewer on Debian — the same `#[cfg]` sets).

`cargo test --workspace` needs the packaged FFmpeg prefix reachable on macOS and
one environment variable on each remote, or the run dies before a single test:

```sh
# macOS: pin the cache prefix into the cargo config instead of exporting a
# variable — SIP strips DYLD_* from /bin/bash and /usr/bin/timeout, so the
# variable cannot reach the lanes a shell script runs.
bash scripts/configure_macos_cargo_for_ffmpeg.sh \
  "$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install"
# Debian: same idea, the host's own FFmpeg prefix
export LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"
```

Without it the failure is `error while loading shared libraries:
libavutil.so.60: cannot open shared object file` (Debian, exit status 127) or
`dyld[…]: Library not loaded: @rpath/libavutil.60.dylib` → `signal: 6, SIGABRT`
on macOS. And the prefix `.cargo/config.toml` names must be the one that exists
on that host: a config copied from another machine carries
`FFMPEG_DIR = { …, force = true }` and `force` wins over the environment, so the
build links against a path that is not there. That is a host-configuration
defect, not a code one — it presented as seven failing bridge lanes
(`api::motion_library::tests::*` with `MOTION_ENCODER_UNAVAILABLE The software
encoder is unavailable: Invalid argument`, and
`preview::desktop::*` with `no usable H.264 encoder for this export`), all of
which pass once the prefix is right.

One more trap on Debian, measured 2026-11-25: **two prefixes on that host ship
`libavutil.so.60` and they are not interchangeable.** `~/or-build/ffmpeg-8.1.3-install`
is the one `scripts/build_linux_ffmpeg.sh` produces and the one
`~/.cargo/config.toml` pins — it has the `wav` muxer, the `png`/`mjpeg`/`webp`
decoders and `libx264`/`h264_vaapi`/`h264_nvenc`. `apps/or_app/build/local-deb/ffmpeg-install`
is a much smaller prefix left by a packaging run: same library *names and major
version*, 16 decoders instead of 35, 15 encoders instead of 19, and no `wav`
muxer and no H.264 encoder at all. Because both export `libavutil.so.60`,
pointing `LD_LIBRARY_PATH` at the small one does not fail loudly — the binaries
load and the codec-dependent lanes fail later with `no usable H.264 encoder for
this export` and `ExportEncodeError("Invalid argument")` from
`crates/or_media/tests/wav_stem_export.rs`, which reads as a code defect and is
not one. Use the prefix the cargo config pins, and when the two disagree, prefer
rebuilding from the recipe over editing `LD_LIBRARY_PATH`.

The Flutter lane of the same revision, per host, for the same reason — the
mechanism is different (declared `skip:` and `markTestSkipped`) but the rule is
identical, so the two tables are read the same way (854 discovered on each host;
the runner's `~6`/`~7` counts the declared skips only, so the passing column is
what adds up):

| Host | Flutter tests discovered | Passed | Skipped |
|---|---|---|---|
| macOS | 854 | 854 | 0 |
| Debian | 854 | 848 | 6 |
| Windows | 854 | 847 | 7 |

Measured at `02840f67` on all three hosts by reading each run's own `test result:`
lines (not by trusting one host's total), after the loudness round added 9 lanes and
the glow/grain round added 7.

Those numbers are from before the round that grew the suite; the current shape,
measured 2026-11-28 at `578a029a`, is macOS **1042**, Debian **1036 passed and
6 skipped**, Windows **1035 passed and 7 skipped** (the host-refusal round added one
Rust integration lane and no Flutter lane), and before it
at `95e41699` it was macOS **1042**, Debian **1036 passed and
6 skipped**, Windows **1035 passed and 7 skipped** (the export-table round added one
Rust integration lane and no Flutter lane, so the window counts did not move from
`d4725b73`), and before it
at `d4725b73` it was macOS **1042**, Debian **1036 passed and
6 skipped**, Windows **1035 passed and 7 skipped** (the self-enforcing refusal-table
round added three Rust lanes and no Dart lane, so the Flutter counts did not move),
and before it
at `5124413c` it was macOS **1042**, Debian **1036 passed and
6 skipped**, Windows **1035 passed and 7 skipped** (the refusal-table round added one
Dart unit lane and changed no Rust), and before it
at `95fac201` it was macOS **1041**, Debian **1035 passed and
6 skipped**, Windows **1034 passed and 7 skipped** (the tab-switch round added one
widget lane; the rounds' 5–7 minute runs are the native-assets hook rebuilding the Rust
bridge, not dependency resolution — see the note below), and before it
at `b4bd02fe` it was macOS **1040**, Debian **1034 passed and
6 skipped**, Windows **1033 passed and 7 skipped** (the project-switch round added one
widget lane; the first three Windows runs stalled in dependency resolution before the
runner started, and the fourth measured the suite in 5 m 40 s), and before it
at `cf342c8a` it was macOS **1039**, Debian **1033 passed and
6 skipped**, Windows **1032 passed and 7 skipped** (the refresh-carrying round added
one widget lane), and before it
at `c2546c91` it was macOS **1038**, Debian **1032 passed and
6 skipped**, Windows **1031 passed and 7 skipped** (the load-more round added one
widget lane), and before it
at `865ac5d1` it was macOS **1037**, Debian **1031 passed and
6 skipped**, Windows **1030 passed and 7 skipped** (the search-field round added two
widget lanes and adjusted five), and before it
at `b2c6113e` it was macOS **1035**, Debian **1029 passed and
6 skipped**, Windows **1028 passed and 7 skipped** (the search-cost round changed no
Flutter lane), and before it
at `63d5afef` it was macOS **1035**, Debian **1029 passed and
6 skipped**, Windows **1028 passed and 7 skipped** (the job-code round changed no
Flutter lane; its export-table lane lives in an existing widget test file), and
before it
at `39ffd72d` it was macOS **1035**, Debian **1029 passed and
6 skipped**, Windows **1028 passed and 7 skipped** (the audio-failure round added
two mapper lanes), and before it
at `59c11287` it was macOS **1033**, Debian **1027 passed and
6 skipped**, Windows **1026 passed and 7 skipped** (the missing-source round added
two viewer lanes), and before it
at `a039fdd3` it was macOS **1031**, Debian **1025 passed and
6 skipped**, Windows **1024 passed and 7 skipped** (the fused-run round changed no
Flutter lane), and before it
at `87990d3d` it was macOS **1031**, Debian **1025 passed and
6 skipped**, Windows **1024 passed and 7 skipped** (the banding round changed no
Flutter lane), and before it
at `e456cd27` it was macOS **1031**, Debian **1025 passed and
6 skipped**, Windows **1024 passed and 7 skipped** (the curve-table round changed
no Flutter lane), and before it
at `f9d3ebf6` it was macOS **1031**, Debian **1025 passed and
6 skipped**, Windows **1024 passed and 7 skipped** (the motion-drop round added one
widget lane and three unit lanes, and no Rust lane), and before it
at `18b65c5a` it was macOS **1027**, Debian **1021 passed and
6 skipped**, Windows **1020 passed and 7 skipped** (the refusal round added four
Flutter lanes and no Rust lane), and before it
at `9e5b7a1c` it was macOS **1023**, Debian **1017 passed and
6 skipped**, Windows **1016 passed and 7 skipped** (the colour-matrix round added
four Rust lanes and no Flutter lane), and before it
at `dbfa43b1` it was macOS **1023**, Debian **1017 passed and
6 skipped**, Windows **1016 passed and 7 skipped** (the transition-banding and
compositor-ordering rounds added two Rust lanes and no Flutter lane), and before it
at `f7dee0ae` it was macOS **1023**, Debian **1017 passed and
6 skipped**, Windows **1016 passed and 7 skipped** (the transition-weight round added
two Rust lanes and no Flutter lane), and before it
at `920a3bf2` it was macOS **1023**, Debian **1017 passed and 6 skipped**, Windows
**1016 passed and 7 skipped** (the engine-search round added one
Flutter lane that searches 120 rows for a match on page three, and two Rust lanes for
the core filter and the CLI flag), and before it
at `290f12b8` it was macOS **1022**, Debian **1016 passed and
6 skipped**, Windows **1015 passed and 7 skipped** (the filter round added one Flutter
lane that mounts the real panel with 212 items and 50 loaded), and before it
at `2982cdaf` it was macOS **1021**, Debian **1015 passed and
6 skipped**, Windows **1014 passed and 7 skipped** (the large-library round added no
Rust lanes and one Flutter lane that lays out five thousand media rows and pins the
wall clock), and before it
at `9b6f6c16` it was macOS **1020**, Debian **1014 passed and
6 skipped**, Windows **1013 passed and 7 skipped** (the window-side batch relink
added one Rust lane and one Flutter lane: the button appears only when a source is
missing, and the app sends the folder's files rather than a location it re-derives),
and before it
at `43ab956d` it was macOS **1019**, Debian **1013 passed and
6 skipped**, Windows **1012 passed and 7 skipped** (the matcher round added one
Rust lane and no Flutter ones, and its Windows run found the same class of
platform-dependent lane a third time: `MediaSourceRef::from_file_path` requires an
ABSOLUTE path, so `/archive/clip.mp4` panicked at the lane's own `.expect`), and
before it
at `4a77d657` it was macOS **1019**, Debian **1013 passed and
6 skipped**, Windows **1012 passed and 7 skipped** (the bounded-search round added
one Rust lane and no Flutter ones), and before it
at `50840d83` it was macOS **1019**, Debian **1013 passed and
6 skipped**, Windows **1012 passed and 7 skipped** (the moved-folder round added
three Rust lanes and no Flutter ones), and before it
at `d070b95f` it was macOS **1019**, Debian **1013 passed and
6 skipped**, Windows **1012 passed and 7 skipped** (the media-source round added
three Rust lanes and no Flutter ones, and its Windows run found a real
platform-dependent assertion: the lane compared the stored `file:` URI against the
native path it passed in, which passes on Debian and fails on Windows), and before it
at `43779518` it was macOS **1019**, Debian **1013 passed and
6 skipped**, Windows **1012 passed and 7 skipped** (the refusal-sentence round
added two Flutter lanes and no Rust ones), and before it
at `bc78de73` it was macOS **1017**, Debian **1011 passed and
6 skipped**, Windows **1010 passed and 7 skipped** (the flag-surface round added
two Rust lanes and no Flutter ones), and before it
at `1596ed2d` it was macOS **1017**, Debian **1011 passed and
6 skipped**, Windows **1010 passed and 7 skipped** (the two verb-surface rounds
added two Rust lanes and no Flutter ones), and before it
at `b630990a` it was macOS **1017**, Debian **1011 passed and
6 skipped**, Windows **1010 passed and 7 skipped** (the first verb-surface round
added one Rust lane and no Flutter ones), and before it
at `1f05fc13` it was macOS **1017**, Debian **1011 passed and
6 skipped**, Windows **1010 passed and 7 skipped** (the remembered-view round
added three Flutter lanes and no Rust ones), and before it
at `023949c8` it was macOS **1014**, Debian **1008 passed and
6 skipped**, Windows **1007 passed and 7 skipped** (the
Rust workspace beside it at `578a029a`: Debian **2037** passed / 41 ignored, macOS
**2038** and Windows **2016** (the host-refusal round added one `or_app_bridge`
integration lane), and before it at `95e41699` it was Debian **2036** passed / 41
ignored, macOS
**2037** and Windows **2015** (the export-table round added one `or_app_bridge`
integration lane that reads the bridge's source), and before it at `d4725b73` it was
Debian **2035** passed / 41 ignored, macOS
**2036** and Windows **2014** (the self-enforcing refusal-table round added three
`or_app_bridge` integration lanes that read both sources), and before it at `cf342c8a`
it was Debian **2032** passed / 41 ignored, macOS
**2033** and Windows **2011** (the refresh-carrying round changed no Rust at all), and
before it at `c2546c91` it was Debian **2032** passed / 41 ignored, macOS
**2033** and Windows **2011** (the load-more round changed no Rust at all), and before
it at `865ac5d1` it was Debian **2032** passed / 41 ignored, macOS
**2033** and Windows **2011** (the search-field round changed no Rust at all), and
before it at `b2c6113e` it was Debian **2032** passed / 41 ignored, macOS
**2033** and Windows **2011** (the search-cost round added one `or_core::media` lane
and changed no other), and before it at `63d5afef` it was Debian **2031** passed / 41
ignored, macOS
**2032** and Windows **2010** (the job-code round added three lanes: two in
`or_core::jobs` and one in the bridge's job view), and before it at `39ffd72d` it
was Debian **2028** passed / 41 ignored, macOS
**2029** and Windows **2007** (the audio-failure round added three `or_app_bridge`
lanes), and before it at `59c11287` it was Debian **2025** passed / 41 ignored, macOS
**2026** and Windows **2004** (the missing-source round added two `or_app_bridge`
lanes), and before it at `a039fdd3` it was Debian **2023** passed / 41 ignored, macOS
**2024** and Windows **2002** (the fused-run round added one `or_render` lane),
and before it at `87990d3d` it was Debian **2022** passed / 41 ignored, macOS
**2023** and Windows **2001** (the banding round added two `or_render` lanes),
and before it at `e456cd27` it was Debian **2020** passed / 41 ignored, macOS
**2021** and Windows **1999** (the curve-table round added five `or_render` lanes),
and before it at `f9d3ebf6` it was Debian 2015 passed / 41 ignored, macOS
2016 and Windows 1994 (the motion-drop round changed no Rust, so the totals are
the same as the round before it), and before it at `18b65c5a` it was Debian 2015
passed / 41 ignored, macOS
2016 and Windows 1994 (the refusal round changed no Rust, so the totals are the
same as the round before it), and before it at `9e5b7a1c` it was Debian 2015
passed / 41 ignored, macOS
2016 and Windows 1994 (the colour-matrix round added four Rust lanes), and before it at
`dbfa43b1`: Debian 2011 passed / 41 ignored, macOS
2012 and Windows 1990 (the transition-banding round added one Rust lane and the
compositor-ordering round another), and before it at `f7dee0ae`: Debian 2009 passed / 41 ignored, macOS
2010 and Windows 1988, and before it
at `920a3bf2` Debian 2007 passed / 41 ignored, macOS
2008 and Windows 1986, and before it at `290f12b8` Debian 2005 passed / 41 ignored, macOS
2006, Windows 1984 (the filter round added one Flutter lane and no Rust lane), and
before it
at `585eb774` it was Debian 2005 passed / 41 ignored, macOS
2006, Windows 1984 (the reading-verb round added one CLI lane and no Flutter lane,
so the window counts stood from `2982cdaf`), and before it
at `2982cdaf` it was Debian 2004 passed / 41 ignored, macOS
2005, Windows 1983 — the totals differ per host by design, so a per-host figure is never
compared with another host's; the bus-mute round itself measured 1991 at
`1cc7d209` before the two docs commits on top (the shell rounds that followed —
the departure preview, the strip gestures and the remembered playhead — added
Flutter lanes and no Rust ones, so the workspace total did not move), and before it
the pitch round
measured 1981/1982/1960 at `ef77f52d`, the seek round 1968/1969/1947 at
`9a7b518a`, the save-outlast round 1953/1954/1932 at `37139ed6`, the scopes round
1943/1944/1922 at `f8695368` and the readback round 1939/1940/1918 at
`2b34b916`) — and one earlier
Windows run (`e15f5586`) FAILED (`957 passed, 7 skipped, 1 failed`), which is the
case for running this lane on that host rather than reasoning about portability. Windows runs the Flutter lane
in full — it is not a host where the UI suite is unverified. Reaching it takes the
three-part recipe above plus the temp-cache clearing in the traps below, which is
why an earlier revision of this page reported it as never run.

The Windows numbers are measured at several revisions in a row (`954` at
`8c88a92f`, `955` at `51281fc5`, `957` at `ab1c9291`, `982` at `6b4d4da8`, `984` at
`0510a021`, `987` at `b3def177` and again at `176dcb39`, `992` at `83420ebd`,
`994` at `6f050e44`, `995` at `c53238c2` and again at `2b34b916`, `997` at
`37139ed6`, `1002` at `9a7b518a`), so the
earlier "954" recorded here was a measurement, not a guess that happened to be
close. The Windows lane needs the Rust toolchain on `PATH` as well as Flutter's:
run through a `.ps1` with only `C:\orb\flutter\bin` prepended, the native-asset
build fails with `Building native assets failed` before a single test runs.

**A fixture removes itself, or the suite eventually cannot run.** This host's
`/tmp` is a 7.7 GB tmpfs and it reached 0 bytes free, and the first symptom was
`error: failed to write ... due to error No space left on device (os error 28)` from
`cargo expand` during `scripts/regenerate_bindings.sh` — a failure that names the
wrong thing entirely. The inventory was 22 385 leftover `or-*` directories taking
6.7 GB, every one of them written by a lane. There are now three rules:

- A lane that needs somewhere to write uses `or_scratch::Scratch`, which removes
  the directory in `Drop` — so it cleans up when a lane PANICS, which is exactly
  when a person re-runs it.
- Uniqueness is not optional. Two lanes in one binary must never share a fixture
  directory; `Scratch` puts the process id and a counter in the name, because two
  lanes here once deleted each other's staging folder.
- `let _ = std::fs::remove_dir_all(&path);` BEFORE creating is not cleanup: it
  protects against a stale run and leaves this run's directory behind. `ctx.path`
  in a fixture is a leak; a guard is not.

A fixture that must outlive individual lanes — a compiled stub shared through a
`OnceLock`, say — belongs under `target/or-test-tmp/`, off the tmpfs, not in the
system temporary directory.

**What Windows found that three other hosts could not.** At `e15f5586` the lane
`user_asset_panel_test.dart::the facts a person states are the facts that are
stored` failed on Windows alone:

```text
Expected: 'knock'
  Actual: '/tmp/knock'
```

The entry name was taken with `path.split(Platform.pathSeparator).last`, and a
forward slash is not this host's separator, so the whole path stayed in the name.
Debian and macOS passed because their separator is `/`. A path a build is handed
did not necessarily come from that build's platform, so the split is on both
separators now, and `a name is taken from the file whatever separators the path
has` runs a POSIX path, a backslash path and a Windows path with forward slashes
through the same dialog.

Every host discovers 33 ignored tests, so the ignored set is identical and the
whole difference is in what is compiled at all. (This table is re-taken at each
revision; the counts above are the tree as of 2026-11-16, after the effect
library, saved presets, tone curves, lookup tables, colour wheels the curve
graph editor and the scopes added 56 tests. All three
rows are measured at this revision.) The diff is exact and short:

- **macOS only, 2 tests** — `server::tests::macos_runtime_directory_*`, which
  require `TMPDIR` and a bindable Unix socket path.
- **Debian only, 1 test** — `android_media_io::tests::clear_and_final_capability_drop_close_the_actual_duplicate_fd`, gated `target_os = "linux"`.
- **Windows only, 2 tests** — `windows::tests::runtime_directory_descriptor_and_named_pipe_have_owner_only_dacls`, the Windows ACL counterpart, and `windows::tests::a_client_that_says_nothing_is_dropped_at_the_handshake_deadline`, which needs a real named pipe to prove the read deadline. The Unix equivalent of that deadline is a socket option set in `crates/or_ipc/src/server.rs`, so its bound cannot be tested through the pipe path and has no Windows twin.
- **Absent on Windows, 23 tests** — the `cfg(unix)` set: SAF descriptor and seekable-IO cases (`android_media_io`, `seekable_io`, `software_decode`), symlink-reconciling cache tests, an OS-string path test, a symlink-refusing managed-input test, four `encoder::destination_tests` that make a folder refuse writes with `chmod`, and one IPC client test over a Unix socket.

So the Windows number is not evidence that tests were lost or disabled. It is the
same suite on a platform where `chmod`, symlinks and Unix sockets do not exist, and
the difference is visible only because the audit diffed the test **names** per host
instead of trusting one host's total. That is the rule this section exists to
record: a per-host total is a claim about that host, and a cross-platform claim
needs the sets.

## Formatting

`cargo fmt --all` and `dart format lib test` (from `apps/or_app`) are both part of
`scripts/acceptance.sh`, and both run with `--set-exit-if-changed` semantics: a
formatting difference FAILS the gate rather than being fixed by it. Run them before
committing, or the gate will report a failure whose only content is whitespace.

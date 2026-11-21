# Test Inventory and Strategy

Last reviewed: 2026-11-21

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
- UI behaviour: run the affected scenario with `scripts/or_ui.py`; add a scenario
  for a new journey.

## Why the Flutter count differs per host

All three hosts discover the same 685 tests. What differs is how many of them
skip, and the reason is host privilege, not lost assertions. Measured
2026-11-15 by running the lane on each host and reading its own skip lines:

| Host | Discovered | Passed | Skipped | Why |
|---|---|---|---|---|
| macOS | 685 | 685 | 0 | — |
| Debian | 685 | 680 | 5 | the macOS-only file picker and `say` tests |
| Windows | 685 | 679 | 6 | those five, plus one that needs a privilege Windows withheld — Developer Mode is now present, so the symlink trio runs |

The five platform skips:

| Test | Skipped unless |
|---|---|
| `apps/or_app/test/project_file_picker_test.dart:61` | `Platform.isMacOS` (it drives the macOS file picker) |
| `apps/or_app/test/voiceover_service_test.dart:99` | `Platform.isMacOS` (the service runs macOS `say`) |
| `apps/or_app/test/voiceover_service_test.dart:131` | same |
| `apps/or_app/test/voiceover_service_test.dart:140` | same |
| `apps/or_app/test/voiceover_service_test.dart:164` | same |

The three that only a Windows account without Developer Mode or elevation skips
are `apps/or_app/test/source_path_test.dart:48` and `:63` (declared through
`_symlinkSkipReason`) and `apps/or_app/test/resource_center_test.dart:249`
(a runtime `markTestSkipped`), all reporting
`A required privilege is not held by the client`. They run on macOS and Debian.

Two different mechanisms, so two different reporting shapes: a declared `skip:`
is counted by the runner as a passing test whose body never runs (`~5` on
Debian), while a runtime `markTestSkipped` is not (`~8` on Windows, of which
three are the symlink trio). That is why Debian shows `~5` and Windows `~8` for
the same suite, and why the totals must not be compared across hosts as if one
host's number covered another.

`source_path_test.dart`'s symlink couple is therefore *conditionally* skipped,
not always: on a Windows host with Developer Mode it runs, and the `~8` becomes
`~6`.

### The Rust lane differs per host for a second, separate reason

`cargo test --workspace` also counts differently, and the cause is entirely
different from the Flutter one — it is `#[cfg]` on test functions, not the runner's
skip accounting. Measured at the end of this pass by listing every test name on
each host and diffing the sets, not by comparing totals:

| Host | Tests discovered | Passed | Ignored | Source files absent |
|---|---|---|---|---|
| macOS | 1 310 | 1 275 | 35 | — |
| Debian | 1 309 | 1 274 | 35 | 1 Debian-only descriptor test; 2 macOS-only socket-path tests |
| Windows | 1 289 | 1 254 | 35 | 23 Unix-only tests, 2 Windows-only tests |

Measured at `02840f67` on all three hosts by reading each run's own `test result:`
lines (not by trusting one host's total), after the loudness round added 9 lanes and
the glow/grain round added 7.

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

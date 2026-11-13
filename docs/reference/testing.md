# Test Inventory and Strategy

Last reviewed: 2026-11-13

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

## What to run

- Focused first: `cargo test -p <crate>`; escalate to the workspace only when the
  change crosses crates.
- Flutter: `cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub`.
- UI behaviour: run the affected scenario with `scripts/or_ui.py`; add a scenario
  for a new journey.

## Why the Flutter count differs per host

`flutter test` reports a different total on macOS than on Debian and Windows, and
that is a property of five tests, not of five lost assertions. The runner counts a
whole-file `skip:` as a passing test whose body never runs, so a host-skipped test
appears in the total on every platform and simply does nothing on the others. On
this tree the five are:

| Test | Skipped unless |
|---|---|
| `apps/or_app/test/project_file_picker_test.dart:61` | `Platform.isMacOS` (it drives the macOS file picker) |
| `apps/or_app/test/voiceover_service_test.dart:99` | `Platform.isMacOS` (the service runs macOS `say`) |
| `apps/or_app/test/voiceover_service_test.dart:131` | same |
| `apps/or_app/test/voiceover_service_test.dart:140` | same |
| `apps/or_app/test/voiceover_service_test.dart:164` | same |

So macOS runs `644` of which all pass, and Debian and Windows run `639` plus the
five skips the runner still counts — the same
`+639 ~5` total, with `~5` naming the skips. (The five tests themselves are the
constant; only the passing total moves as tests are added, which is why the numbers
here are quoted with the date they were taken.) `source_path_test.dart`'s symlink
couple (`:48`, `:63`) is often assumed to be part of this set and is not: it skips
only when the host cannot create symlinks, so it runs on all three of these hosts.

A green `flutter test` on one host is therefore a statement about that host's test
set. It is not a three-platform claim, and the two numbers must never be quoted as
if one of them covered all three.

### The Rust lane differs per host for a second, separate reason

`cargo test --workspace` also counts differently, and the cause is entirely
different from the Flutter one — it is `#[cfg]` on test functions, not the runner's
skip accounting. Measured at the end of this pass by listing every test name on
each host and diffing the sets, not by comparing totals:

| Host | Tests discovered | Passed | Ignored | Source files absent |
|---|---|---|---|---|
| macOS | 1 027 | 994 | 33 | — |
| Debian | 1 026 | 993 | 33 | 2 macOS socket-path tests |
| Windows | 1 005 | 972 | 33 | 23 Unix-only tests |

Every host discovers 33 ignored tests, so the ignored set is identical and the
whole difference is in what is compiled at all. (This table is re-taken at each
revision; the counts above are the tree as of 2026-11-13, after this pass added 30
tests.) The diff is exact and short:

- **macOS only, 2 tests** — `server::tests::macos_runtime_directory_*`, which
  require `TMPDIR` and a bindable Unix socket path.
- **Debian only, 1 test** — `android_media_io::tests::clear_and_final_capability_drop_close_the_actual_duplicate_fd`, gated `target_os = "linux"`.
- **Windows only, 1 test** — `windows::tests::runtime_directory_descriptor_and_named_pipe_have_owner_only_dacls`, the Windows ACL counterpart.
- **Absent on Windows, 23 tests** — the `cfg(unix)` set: SAF descriptor and seekable-IO cases (`android_media_io`, `seekable_io`, `software_decode`), symlink-reconciling cache tests, an OS-string path test, a symlink-refusing managed-input test, four `encoder::destination_tests` that make a folder refuse writes with `chmod`, and one IPC client test over a Unix socket.

So the Windows number is not evidence that tests were lost or disabled. It is the
same suite on a platform where `chmod`, symlinks and Unix sockets do not exist, and
the difference is visible only because the audit diffed the test **names** per host
instead of trusting one host's total. That is the rule this section exists to
record: a per-host total is a claim about that host, and a cross-platform claim
needs the sets.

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

So macOS runs `639` of which all pass, and Debian and Windows run `634` plus the
five skips the runner still counts — the same
`+634 ~5` total, with `~5` naming the skips. `source_path_test.dart`'s symlink
couple (`:48`, `:63`) is often assumed to be part of this set and is not: it skips
only when the host cannot create symlinks, so it runs on all three of these hosts.

A green `flutter test` on one host is therefore a statement about that host's test
set. It is not a three-platform claim, and the two numbers must never be quoted as
if one of them covered all three.
- Export: inspect the artifact independently (`ffprobe`, decode), never the job
  status.

## Determinism rules

- Domain and CPU reference paths are deterministic; assert exact behaviour there.
- GPU/image comparisons must not assume bit-identical pixels across backends:
  use per-channel tolerance, max error, differing-pixel percentage or perceptual
  thresholds as appropriate, and fail clearly on semantic regressions.
- Preview and export golden cases verify the same edit semantics while allowing
  different resolution, quality, scheduling and encoders.
- No wall-clock dependence and no network in deterministic tests.

## Widget-test trap: no real I/O inside `testWidgets`

A `testWidgets` body runs inside fake async, so a real `dart:io` future — reading
a settings file, writing a temp directory — never completes and the test hangs
instead of failing. Anything the UI reads before showing a surface takes an
injected seam: `EditorSettingsStore(loader:, saver:)` exists for exactly that,
and `apps/or_app/test/widget_test.dart` builds an in-memory store so the export
dialog opens. Injecting the user's real file, or awaiting `File` APIs in the test
body, is a defect in the test, not the app.

## Fixtures

Use generated or lawfully reusable small fixtures. Real-media fixtures are pinned
by exact source and licence. Do not commit generated media or model weights.

## Related

- [quality.md](quality.md)
- [operations/verification.md](../operations/verification.md)
- [operations/ui-harness.md](../operations/ui-harness.md)

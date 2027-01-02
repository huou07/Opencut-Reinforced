# Verification and Evidence

Last reviewed: 2026-12-26

Purpose: which check answers which question, and how to report honestly. Pick the
cheapest check that answers the question, then exercise the real path needed.

## Rules

Original rule 3 of this repository (in force since the first commit, restated
once here so `AGENTS.md` stays a routing page): every substantive implementation
change updates or adds the relevant automated tests when behaviour is added or
changed. Before handing work back: run the relevant tests, lint/static checks,
formatting and build/type checks where configured, and the relevant
acceptance/integration checks where available; all relevant checks must pass.
If a check cannot run because of a real environment limitation, do not claim it
passed — document exactly what was not run, why, and the strongest available
alternative verification. For documentation-only or local-tooling-only changes
where an automated product test is not meaningful, report `tests: N/A` with the
reason; do not invent a fake test.

Checked mechanically by `python3 scripts/check_workflow_rules.py` (the pages own
the rules and no second copy is kept in `AGENTS.md`) and by the check ladder
below.

## Evidence classes

| Class | Means |
|---|---|
| IMPLEMENTED | the source change exists |
| VERIFIED_SOURCE | relevant source checks/tests passed |
| VERIFIED_BEHAVIORAL | real app interaction and canonical state observed |
| VERIFIED_VISUAL | named real-app view inspected at stated size/state |
| VERIFIED_NATIVE | built app launched on this host (debug/packaged named) |
| UNVERIFIED / BLOCKED / FAILED / NOT RUN | explicit state, never implied |

No class promotes another: build ≠ journey, widget test ≠ journey, screenshot ≠
journey, passing export job ≠ valid file.

## Check ladder

| Question | Check |
|---|---|
| Repository rules | `bash scripts/check-repo.sh` (source gate; run once per increment) |
| One crate format/check/test | `scripts/check-crate.sh <crate> [--filter <name>] [--test <target>] [--no-test]` |
| Rust contracts | `cargo test -p <crate>` (`or_app_bridge`: add `-- --test-threads=1`) |
| Flutter contracts | `cd apps/or_app && flutter analyze --no-pub && flutter test --no-pub` |
| Real UI behaviour | `python3 scripts/or_ui.py run scripts/ui_scenarios/<name>.json` |
| Built app works | launch bundle and drive its window; [local-macos.md](local-macos.md) / [local-lab.md](local-lab.md) |
| Exported file valid | independent probe/playback (`ffprobe`, decode) |
| Whole capability end to end | owning `scripts/acceptance_*.sh` builder; one `RESULT:` line |
| Fast enough | measured workload with recorded build, fixture, backend, machine |

Missing tool = `LOCAL ENVIRONMENT BLOCKED`, never a source failure.

Known main baselines (do not re-debug outside scope):
- `or_app_bridge` tests need `--test-threads=1`.
- `or_render::scene3d_import::…animated_gltf_reuses_static_parse…` fails on main.

## Reporting

Report exact check, build, source revision, artifact and unverified states. Local
host evidence is not a hosted cross-platform claim. Report in Vietnamese; quote
commands, paths, gate output and error text verbatim in English. Language rule:
[docs-maintenance.md](docs-maintenance.md#language).

## Related

- [workflow.md](workflow.md)
- [local-macos.md](local-macos.md)
- [ui-harness.md](ui-harness.md)
- [reference/quality.md](../reference/quality.md)
- [reference/testing.md](../reference/testing.md)

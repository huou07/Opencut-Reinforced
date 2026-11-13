# 2026-11-13 — three repository gates that were lying

Last reviewed: 2026-11-13

Scope: the repository gates as they stood at `1bfd72e4`, audited on macOS and
Debian. Three defects, all of the same class: a check that reported success over a
smaller scope than it claimed, or reported only failure without saying which check
failed. None of them is a product bug, and all of them undermine the evidence the
rest of the mission depends on.

## 1. `check-locks.sh` failed on a clean tree, at every revision since 3131a8f5

`bash scripts/check-locks.sh` resolves each committed `Cargo.lock` with
`cargo metadata --locked --offline`, and the second one refuses:

```
lock: tools/ffmpeg-link-probe
error: cannot update the lock file .../tools/ffmpeg-link-probe/Cargo.lock
because --locked was passed to prevent this
```

Reproduced in a throwaway worktree at `1bfd72e4` and again at `0b49616f`, so this
is not a property of this session's tree. The cause is `3131a8f5`, which added
`resvg` to `or_media` (so the app could rasterise vector artwork) without
refreshing the link probe's lock, which depends on `or_media` by path.

This is *exactly* the drift the gate was written to catch — its own comment says a
version bump that is not carried into the probe lock "fails there and nowhere
else" — and it has been catching it, silently, ever since. It stayed invisible
because the failure reads like a toolchain complaint and because of defect 3.

The fix resolves the probe lock offline and keeps the result. The new lock only
**adds** 44 packages (resvg and its tree) and changes no existing version, which is
what a new dependency of a path dependency looks like. `--locked` now resolves for
both workspaces, and a second run confirms it is stable rather than oscillating.

## 2. `check-repo.sh` linted 34 shell scripts on macOS and 0 on Debian

The shell lint is guarded by `command -v shellcheck`, so on a host without the
tool it prints a warning and carries on. Both hosts then report
"Repository hygiene checks passed", and the two results are not the same result: on
macOS 34 scripts were linted, on Debian none were.

A gate that silently shrinks its own scope is the same defect as a gate that checks
nothing. It now fails hard when `OR_REQUIRE_SHELLCHECK` is set — the hosted lanes
have the tool installed — and otherwise warns with the count of scripts that went
unlinted, so an unlinted run can never be quoted as a linted one. Verified:
`shellcheck -S warning` is clean across `scripts/*.sh` on macOS.

## 3. `acceptance.sh` said FAIL without saying which check failed

The aggregate line was `PROJECT_ACCEPTANCE=FAIL` and nothing else in the tail
identified the lane. Chasing defect 1 and defect 4 both started with a full
re-run because the summary did not say what to look at. The `run` helper now records
each failing lane and its exit code, and the summary prints all of them.

## 4. `dart format` drift, already present at the base revision

```
Changed lib/shell/app_shell.dart
Changed test/widget_test.dart
```

Confirmed at `1bfd72e4` in a separate worktree, so the drift was committed before
this session. The differences are cosmetic — one wrapped expression, one
`testWidgets` signature the formatter pulls onto a line, one inserted blank line —
and formatting them changed no behaviour: `flutter analyze --no-pub` reports no
issues and `flutter test --no-pub` passes `+639` after the change.

## Flutter test counts: 639 and 634 are the same set

Recorded here because the mission asked for the discrepancy to be settled rather
than repeated. The runner counts a whole-file `skip:` as a passing test whose body
never runs, so the total on every host includes the same five skipped tests and the
difference is in what executes:

| Test | Skipped unless |
|---|---|
| `apps/or_app/test/project_file_picker_test.dart:61` | `Platform.isMacOS` |
| `apps/or_app/test/voiceover_service_test.dart:99` | `Platform.isMacOS` (runs macOS `say`) |
| `apps/or_app/test/voiceover_service_test.dart:131` | same |
| `apps/or_app/test/voiceover_service_test.dart:140` | same |
| `apps/or_app/test/voiceover_service_test.dart:164` | same |

macOS runs `639`, all passing. Debian and Windows run `634` plus `~5` skips that the
runner still counts. `source_path_test.dart`'s symlink pair (`:48`, `:63`) is often
assumed to be part of this set and is **not**: it skips only when the host cannot
create symlinks, so it runs on all three of these hosts. A green `flutter test` on
one host is a statement about that host's test set, never a three-platform claim.
The durable version of this table is in
[reference/testing.md](../../reference/testing.md#why-the-flutter-count-differs-per-host).

## What this page is not

It is not a claim that every remaining gate is honest. It is the record of the four
that were checked closely enough to find the lie, plus the numbers that let the next
person check the ones that were not.

# The acceptance gate's two host gaps, closed

**Date:** 2026-12-10
**Host:** Debian 13 (Linux), cargo 1.98.0 (rustup), Flutter 3.47.5, pinned
FFmpeg 8.1.3 prefix `/home/huou07/or-build/ffmpeg-8.1.3-install`
**Scope:** the two lanes `scripts/acceptance.sh` reported FAIL on this host when
the tree was already clean; both were host-tooling gaps, not product defects.

## What was failing

1. **Rust core/CLI, bridge/IPC/runtime, media crate and media export lanes
   (exit 127 / 101).** The built `or` binary links `libavutil.so.60` and resolves
   it from the pinned FFmpeg 8 prefix, and `acceptance.sh` never put that
   prefix's `lib` on `LD_LIBRARY_PATH` (it only adds the standalone FFmpeg 8
   binaries at `$HOME/.local/ffmpeg8` to `PATH`, for the media-fixture block).
   Every lane that spawns the CLI therefore answered exit 127 —
   `libavutil.so.60: cannot open shared object file` — and the four `or_cli`
   spawn-based tests failed with `assertion failed: human.status.success()` at
   `crates/or_cli/tests/commands.rs:52`.
2. **Bounded Linux UI preflight (exit 1).** `apps/or_app/integration_test/
   linux_editor_preflight_test.dart:127` waited for `find.byType(SnackBar)` after
   a refused media import, but since `0450bcaa` (2026-12-09, "Put the
   editor-message rule at the funnel") a refusal inside the editor is shown in the
   editor's own `_ProjectNotice` row (key `project-notice`), never a SnackBar.
   The product behaviour is unchanged and already covered by
   `apps/or_app/test/widget_test.dart`; the integration lane was stale.

## What changed

| Piece | Path | Why |
|---|---|---|
| Resolve the pinned prefix's lib before the Rust lanes | `scripts/acceptance.sh` (11 lines after the `cd "$ROOT"` block) | `local_gate.sh` already exports `LD_LIBRARY_PATH` for exactly this; the sibling script now does the same, guarded on the prefix existing |
| Assert the editor notice row, not a SnackBar | `apps/or_app/integration_test/linux_editor_preflight_test.dart:130` | the lane now waits for `project-notice`, the same key the widget tests assert |

## Verification

| Lane | Command | Result |
|---|---|---|
| Preflight (real Rust state, Xvfb) | `python3 scripts/run_linux_ui_preflight.py` | exit 0 — `All tests passed!` |
| Acceptance, Rust lanes | `bash scripts/acceptance.sh` | `Rust core and CLI tests` PASS, `Rust bridge, IPC and runtime tests` PASS, `Media probe integration` PASS, `Media artifact integration` PASS, `Media crate tests` PASS, `Media crate codec-enabled export writer` PASS |
| Acceptance, performance | same run | `Performance budget` PASS |
| Acceptance, remaining | same run | `Secret scan` FAIL — see the row below |

## The one remaining FAIL, and why it is not a product defect

`Secret scan` fails on this host only because the apt package provides
gitleaks **8.16.0** (`/usr/bin/gitleaks`, `gitleaks version` → `version is set by
build process`), and 8.16 reports **2** `generic-api-key` findings on
`docs/execution/automation/V2_CONTRACT.json` (commits `454f1597` and `5acda499`).
That file holds a git commit hash in its `design_authority_sha` field
(`git cat-file -t 8f41e0b5f03a9da0797ad5ddf6a65da40f447d09` → `commit`), and the
file is absent at HEAD. The CI-pinned **8.30.1** (SHA-256
`551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb`) reports
**0 findings** on the same tree. The scan is not a gate on this host; CI's pinned
scanner is the authority, and it is clean.

# Opencut Reinforced — Agent Guide

Last reviewed: 2027-01-04

OR is a local-first video editor with one Rust-owned project core shared by the
Flutter UI, the `or` CLI and agents. GPL-3.0-or-later from commit `f887a00f`.

The historical rules of this repository, stated once and owned by the links
below:

| Name and purpose | When to read | Filepath |
|---|---|---|
| Overview — the product summary, supported platforms and install steps | You need what OR is for a reader, or the public install steps | `README.md` |
| **Rule 1 — Architecture direction** | You need why the code is split this way | `docs/architecture/system-overview.md` |
| **Rule 2 — Documentation rule** | Any substantive change | `docs/operations/docs-maintenance.md` |
| **Rule 3 — Test rule** | Before handing work back | `docs/operations/verification.md` |
| Specifications — what OR must do | Before changing behaviour | `docs/specs/README.md` |
| Features — one page per user capability | You are changing what a user can see | `docs/features/README.md` |
| Design — visual language and UX invariants | Any visual or copy decision | `docs/design/README.md` |
| Platforms — one OS page per desktop target | The task is platform-specific | `docs/platforms/README.md` |
| Operations — index of every work procedure | You are doing the work | `docs/operations/README.md` |
| Reference — facts, numbers, matrices, tooling | You need a fact or a script | `docs/reference/README.md` |
| History — archived plans, delivery logs, superseded documents | You need historical detail, not current truth | `docs/archive/README.md` |

| Task | Read first | Run |
|---|---|---|
| Behaviour change / bug fix | owning spec → feature doc → architecture | `scripts/check-crate.sh <crate>` then `bash scripts/check-repo.sh` |
| Rust refactor | architecture → working conventions | `scripts/check-crate.sh <crate> --no-test` → tests |
| Docs / tools / routing | `docs/operations/docs-maintenance.md` | `bash scripts/check-repo.sh` |
| UI/UX change | design index → feature doc → ui-harness | `python3 scripts/or_ui.py`, `flutter test --no-pub` |
| Platform work | `docs/platforms/README.md` → one OS page | page commands |
| Cross-platform / OS adapter | `docs/architecture/os-adapter-layering.md` → `docs/reference/platform-capabilities.md` | `scripts/check-crate.sh or_platform`, `python3 scripts/check_os_boundary.py` |
| Cross-OS rules and labels | `docs/architecture/os-adapter-layering.md` | `or build <deb\|mac\|windows> --plan`, `scripts/or_build_and_test.py <target>` |
| Daily dev vs release | `docs/operations/local-lab.md` | `or test linux --fast`, `scripts/or_fleet.py --deb --mac-ssh HOST --win-ssh HOST` |
| GitHub Release (zero-build CI) | `docs/operations/github-release.md` | Draft release → fresh CI `or test` → publish |

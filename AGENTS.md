# Opencut Reinforced — Agent Guide

Last reviewed: 2027-01-04

OR is a local-first video editor with one Rust-owned project core shared by the
Flutter UI, the `or` CLI and agents. It is **GPL-3.0-or-later from commit
`f887a00f` (2026-12-02)**; everything before that commit is MIT and stays MIT.

Use this page to choose the one domain your task needs, then open the document
that domain's index names. Two levels: this page, then one index, then the page.
Do not read a domain your task does not touch, and do not open an index to decide
something you have already decided.

| Name and purpose | When to read | Filepath |
|---|---|---|
| Overview — the product summary, status, supported platforms and licence | You need what OR is for a reader, or where the public install steps live | `README.md` |
| Specifications — what the product must do, with acceptance criteria and test mapping | Before changing behaviour, or when you need the standard a change must meet | `docs/specs/README.md` |
| Architecture — how the system is built: core, planes, media pipeline, project format, platforms, security | You are changing a subsystem, a boundary or a data flow | `docs/architecture/README.md` |
| Features — one document per user capability, with its contract and gaps | You are changing something a user can see or invoke | `docs/features/README.md` |
| Design — visual language and the UX invariants a UI change must hold | Any visual, layout, copy or interaction decision | `docs/design/README.md` |
| Platforms — macOS, Linux and Windows specifics: build, packaging, backends, profiling, limits | The task depends on one operating system's behaviour | `docs/platforms/README.md` |
| Operations — the work loop, evidence ladder, host commands, permissions, git, docs upkeep, language rule, skills | You are doing the work rather than reading about it | `docs/operations/README.md` |
| Reference — product inventory, roadmap, quality bar, measured rows, capability matrices, tooling, release | You need a fact, a number or an existing script | `docs/reference/README.md` |
| Evidence — dated receipts, measurements and investigation history | You need the original observation behind a durable row | `docs/evidence/README.md` |
| Decisions — recorded architecture decisions and their status | You are questioning why a boundary is where it is | `docs/adr/README.md` |
| History — archived plans, delivery logs and superseded documents | You need historical detail, not current truth | `docs/archive/README.md` |
| Repository gate — required files, whitespace, links, freshness, claims, `or_core` dependencies | Before committing | `scripts/check-repo.sh` |
| Acceptance gate — source gate plus Rust/Flutter lanes and the local performance budget | You need the broadest local check before declaring an increment done | `scripts/acceptance.sh` |
| Working conventions — complexity budget, targeted tests, ownership-based monoliths, post-task rule | Before the first edit of any task | `docs/operations/workflow.md` |

| Task | Read first | Run |
|---|---|---|
| Behaviour change | owning spec → feature doc → architecture | targeted crate test, then `scripts/check-crate.sh <crate>` |
| Bug fix | owning spec/architecture → testing | `scripts/check-crate.sh <crate> --filter <name>` |
| Rust refactor | architecture → this guide's conventions | `scripts/check-crate.sh <crate> --no-test` → tests |
| Docs/tools/routing | `docs/operations/docs-maintenance.md` | `bash scripts/check-repo.sh` |
| UI/UX change | design index → feature doc → ui-harness | `or_ui.py`, `flutter test --no-pub` |
| Platform work | platforms index → one OS page | platform page commands |
| Cross-platform / OS adapter | `docs/architecture/os-adapter-layering.md` → `docs/reference/platform-capabilities.md` + ADR 0029 | `scripts/check-crate.sh or_platform` / `or_os_adapter_deb_x86` / `or_os_adapter_mac_arm`, `python3 scripts/check_os_boundary.py` |
| Release/package | reference release + platform page | acceptance gate |
| Cross-OS rules (stack differences, `[SHARED]`/`[ADAPTER:*]`/`[PACKAGING]`/`[USER-ENV]` labels, one build command, `or test` in step) | `docs/architecture/os-adapter-layering.md` | `or build <deb\|mac\|windows> --plan`, `scripts/or_build_and_test.py <target>` |
| Daily dev vs release (two modes: local fast loop on Debian, optional 3-OS parallel run) | `docs/operations/local-lab.md` | `or test linux --fast`, `scripts/or_fleet.py --deb --mac-ssh HOST --win-ssh HOST` |

One rule: when you add, move or rename documentation, follow
`docs/operations/docs-maintenance.md`; working conventions live in
`docs/operations/workflow.md`. Do not add a second rule here.

Cross-OS rules, in one breath (detail in `docs/architecture/os-adapter-layering.md`):
the three targets keep deliberate stack differences that you do **not**
harmonize (GPL Linux vs LGPL macOS/Windows, x264/AV1, native TTS, Whisper
CPU/Metal/Vulkan, DirectML, named-pipe/Job Object IPC, `command-code` POSIX-only,
`.deb`/`.dmg`/`setup.exe` packaging); label every bug `[SHARED]`, `[ADAPTER:*]`,
`[PACKAGING]` or `[USER-ENV]` before any edit and never put one OS's workaround
into shared code; packaging is always `or build <deb|mac|windows>` or
`scripts/or_build_and_test.py <target>`, never hand-glued FFmpeg/Flutter/packager
commands; and every new feature or fixed defect adds its check to `or test` in
the same change (real evidence, no fake green).

Two working modes (detail in `docs/operations/local-lab.md`):
**Daily dev (default, Debian is the main machine):** stay LOCAL — run
`cargo check` / `scripts/check-crate.sh` / `flutter test` and
`or test linux --fast` (or `--only <suite>`). Do NOT run `or build` to package
`.deb`/`.dmg`/`.exe` and do NOT ssh to the Mac/Windows machines unless the user
asks. `--fast` is the daily loop only: its JSON says `"mode": "fast"` and the
heavy fixed-cost checks are `skipped_fast`, never `pass`.
**Release / 3-OS cross-check (only when the user turns the hosts on and asks):**
`scripts/or_fleet.py --deb --mac-ssh HOST --win-ssh HOST` runs all requested
targets in parallel (a sleeping host is reported `offline` in ~5 s, never a hang)
and merges one JSON; each runs the FULL `or test` (no `--fast`) and
`or build <target>`. Host names are arguments, never hardcoded in `or`.

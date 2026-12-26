# Change Workflow

Last reviewed: 2026-12-26

Purpose: the loop from request to verified local increment, plus the working
conventions every task obeys. Procedure only; contracts are in [specs](../specs/README.md).

## Work loop

| Step | Action | Tool / owner |
|---|---|---|
| 1 Inspect | Branch, HEAD, changed/untracked paths, worktrees in one call | `bash scripts/repo_state.sh` |
| 2 Route | Pick the blocker from roadmap; open only the owning spec/feature/architecture page | `docs/reference/roadmap.md` |
| 3 Locate | Prefer indexed symbol/call lookup before broad search/read | CodeGraph; domain indexes |
| 4 Change | Smallest complete change in the Rust command path; preserve revisions, undo, recovery, format | owning spec |
| 5 Verify | Target the crate/edge first; full crate/gates only at the close | `scripts/check-crate.sh <crate>` |
| 6 Report | State commit, checks, artifacts, unverified states; Vietnamese reply, English artifacts | [git.md](git.md), [docs-maintenance.md](docs-maintenance.md#language) |

## Working conventions

- **Complexity budget.** Every trait, wrapper, layer, file or rule must prove its
  value. No single-implementation traits, no micro-fragmentation, no decorative
  rules, no second editing engine/service/database/orchestrator.
- **Token burn / targeted tests.** Run the cheapest check that answers the
  question; run one targeted test/filter per edit, then the crate gate once when
  the tree is final; run `scripts/check-repo.sh` once per increment after its
  inputs change, not after every edit. Known baselines: `or_app_bridge` tests use
  `--test-threads=1`; `or_render::scene3d_import::…animated_gltf_reuses_static_parse…`
  fails on main — do not re-debug it unless it is in scope.
- **Ownership-based monoliths.** A Rust file owns one domain with its state,
  lifecycle and invariants; keep files readable in 1–2 reads (soft ceiling
  ~1 500–2 000 lines of production code, excluding tests/shaders data). Split at
  an ownership boundary, not by function length; never extract one-use helpers.
  Prefer owned/borrowed slices over clones; `Arc` only for real sharing; runtime
  paths return `Result` instead of `unwrap`/`expect`; every `unsafe` block is
  minimal with a `// SAFETY:` invariant and safe `Drop`.
- **Post-task rule.** Before finishing any task, update the owning doc/schema/
  gotcha (and a tool/command if a new trap was found) so the next task does not
  repeat the lesson. Update `file:fn` entrypoints when a file moves.

## Spec first

- **Before**: compare request against owning spec, architecture, current behaviour
  and tests; improve a missing/thin/wrong spec first. Record an open decision
  rather than inventing behaviour.
- **During**: implementation follows the spec; a contract change needs evidence
  and stated impact. Never relax a requirement, acceptance criterion, edge case or
  quality target to fit the code.
- **After**: walk every requirement/AC and run the test that proves it; list any
  uncovered AC as a test gap.

Rules, template and status labels: [specs/README.md](../specs/README.md).
Evidence classes: [verification.md](verification.md).

## Cross-platform delivery

One codebase, three desktop targets (macOS, Windows, Linux); only the platform
seam branches. Shared presentation over the Rust core. Verify locally on every
reachable host before any hosted action. One PR, one CI run, one release; a gate
that silently shrinks scope on one host is broken and is fixed, not accepted.

## One call per question

- Batch independent shell reads/searches into one call; ask once, then wait.
- Prefer a command that finishes in-call; never re-poll a background job to make
  it finish. Re-run a gate only after a change it can see.
- Keep answers already in context; do not re-read an unchanged file.
- Start from the index: domain README tables and CodeGraph before repo-wide search.

## Repair discipline

After two speculative fixes for the same failure, stop editing: record observed
vs expected, evidence and attempts; run the check that distinguishes the
hypotheses before touching code again.

## Editing-state and architecture discipline

- Rust owns canonical project state/history; Flutter owns presentation and
  bounded read models. Queries/playback/rendering are runtime, not mutations.
- Preserve exact timeline time, revision checks, explicit save, recovery and
  project compatibility. Before changing an interaction, find its command, UI
  callers, undo behaviour and tests.
- Significant, hard-to-reverse boundary changes need an ADR with measured
  evidence. ADR index: [docs/adr/README.md](../adr/README.md).

## Related

- [verification.md](verification.md)
- [permissions.md](permissions.md)
- [local-gate.md](local-gate.md)
- [reference/roadmap.md](../reference/roadmap.md)

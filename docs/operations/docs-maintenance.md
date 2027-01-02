# Documentation Maintenance

Last reviewed: 2026-12-26

Purpose: the shape, routing template, change procedure and language rule for
this documentation set. Canonical for docs rules; working conventions live in
[workflow.md](workflow.md).

## Shape

| Path | Holds |
|---|---|
| `AGENTS.md` | one-sentence intro, domain routing table, task→doc/tool quick table, one rule |
| `docs/specs/` | normative contracts: what must be true and how it is tested |
| `docs/architecture/` | how the system is built; no feature behaviour |
| `docs/features/` | one document per user capability: contract and gaps |
| `docs/design/` | visual language and enforced UI invariants |
| `docs/platforms/` | per-OS build, packaging, backends, profiling, limits |
| `docs/operations/` | how to work: workflow, verification, hosts, git, permissions, docs, skills |
| `docs/reference/` | look-up facts: product, roadmap, quality, measurements, matrices, tooling, release |
| `docs/evidence/` | dated receipts and measurements, indexed by `YYYY-MM/README.md` |
| `docs/adr/` | architecture decisions and status |
| `docs/archive/` | superseded plans, delivery logs, dated historical reports |

## Rules

Original rule 2 of this repository (in force since the first commit, restated
once here so `AGENTS.md` stays a routing page): every substantive code,
behaviour, architecture, configuration, workflow or user-facing change updates
the relevant Markdown documentation in the same logical change. Prefer updating
the existing source-of-truth document over creating a new one for a small
change. Do not create meaningless documentation churn. If documentation
genuinely does not apply, state that in the task report. Keep documentation
synchronised with the implementation.

Checked mechanically by `python3 scripts/check_workflow_rules.py` and
`scripts/check_doc_routing.py`; the review-date window is
`scripts/check_doc_freshness.sh` (both run inside `bash scripts/check-repo.sh`).

- One concern per file; two concerns = two documents. No "miscellaneous".
- Current docs state current truth only. Dated run logs, delivery records and
  superseded plans go to `docs/archive/` (historical roadmap:
  `docs/archive/roadmap-delivery-log.md`).
- One canonical location per fact; summary copies link back to the owner.
- Every current doc under `docs/` starts with a title and
  `Last reviewed: YYYY-MM-DD`. Policy files outside `docs/` keep their format
  and are routed/link-checked only.
- Schema-first format: `Purpose | Schema/Contract | Invariants/Ownership |
  Entrypoints (file:fn) | Commands | Gotchas/Traps`. Prefer tables and short
  rows over prose; cut history already in git log.
- Fact placement: behaviour/quality → spec; decision/limit → architecture/ADR;
  procedure → operations; tool/measurement → reference or platforms; number +
  environment → reference; dated session → evidence.
- Size guard: keep a current doc focused; if it grows past ~600 lines, split by
  ownership or move dated narrative to evidence. Never add a wrapper doc.

## Routing

Two levels exactly: `AGENTS.md` → one domain `README.md` → the page. No third
index. A sub-topic becomes a sibling page in the same domain directory.

### Entry template

In `AGENTS.md` / nested indexes (table form, descending usefulness):

```markdown
| Name and purpose | When to read | Filepath |
|---|---|---|
| Preview specification — transport and pacing contract | You are changing playback | `docs/specs/features/preview-playback/spec.md` |
```

Rules: name is the concept; `When` is a task trigger; `Filepath` is repo-relative
and exists. Never write a placeholder or an uncreated file. Entries describe
enough to decide whether to open the target, never restate its content.

### Reading paths

- Feature/behaviour change: `AGENTS.md` → `docs/specs/README.md` → feature spec →
  `docs/features/README.md` → feature doc → `docs/architecture/README.md` if a
  boundary moves.
- Bug fix: `AGENTS.md` → operations → [workflow.md](workflow.md) → owning spec +
  architecture → [reference/testing.md](../reference/testing.md).
- Performance: `AGENTS.md` → `docs/reference/export-performance.md` →
  `docs/platforms/<os>.md` → component spec.
- UI/UX: `AGENTS.md` → `docs/design/README.md` → design language + UX invariants
  → `docs/features/workspace-ui.md` → [ui-harness.md](ui-harness.md).
- Platform: `AGENTS.md` → `docs/platforms/README.md` → one OS page.
- Testing: `AGENTS.md` → `docs/reference/testing.md` → [verification.md](verification.md).
- Tool/skill: `AGENTS.md` → operations → [skills.md](skills.md) or
  [reference/tooling.md](../reference/tooling.md).
- Docs maintenance: `AGENTS.md` → this page.

## Evidence

Receipts live in `docs/evidence/YYYY-MM-DD/` and are read through
`docs/evidence/YYYY-MM/README.md`. A month folder without an index fails routing;
a receipt missing from its month index fails too. Index rows state only the
receipt name and when to open it.

## Specifications

`docs/specs/` holds the normative contract and test mapping; template, rules and
status catalogue are in [docs/specs/README.md](../specs/README.md). Status labels:
`READY`, `DRAFT`, `NEEDS_EVIDENCE`, `NOT_STARTED`. An empty heading is never a
finished spec.

Spec-first loop: read/improve spec before code; implement to spec; map result to
every requirement/AC and run its test; record uncovered ACs as test gaps.

## When you change documentation

1. Edit/add in the correct directory with title and `Last reviewed`.
2. Update its routing entry at the owning level (`AGENTS.md` only for new domain).
3. Add to `in_scope` in `scripts/check_doc_freshness.sh` when it makes current claims.
4. Add to `required_files` in `scripts/check-repo.sh` when it is a core document.
5. Fix relative links from docs, scripts, skills and other documents.
6. Run `bash scripts/check-repo.sh` (links, freshness, routing, claims).

## Gates

| Gate | Proves |
|---|---|
| `scripts/check_workflow_rules.py` | the three original rules survive in their owning docs, `AGENTS.md` stays a 3-rule routing page, docs carry a review date, the OS allowlist stays ≤ 35 rows, each `or build` target keeps its own profile, `or test` covers the adapters and the GitHub release lane is zero-build |
| `scripts/check_doc_links.py` | every relative link in tracked Markdown resolves |
| `scripts/check_doc_freshness.sh` | current-claim docs carry a recent review date |
| `scripts/check_claims.py` | claim records are well formed and resolve to a real commit |
| `scripts/check_doc_routing.py` | entries exist, every current doc is reachable, `AGENTS.md` stays a routing page |

Archived material is excluded from link/freshness checks. Satellite catalogues
(`tooling/or-agent-workspace/`, `tooling/dsh-or-skills/`) and peripheral policy
files (`SECURITY.md`, `.github/PULL_REQUEST_TEMPLATE.md`,
`crates/or_media/tests/fixtures/README.md`) are routed but out of freshness
scope; their existence is still checked.

## Language

Canonical rule; other documents link here.

- **Conversation/reasoning are Vietnamese.** Replies to the owner, review notes
  and reasoning prose are Vietnamese.
- **Every artifact is English only.** Code, comments, identifiers, commit
  messages, docs, changelog, names, evidence, UI copy and every committed file.
- **Technical terms stay English inside Vietnamese prose** (commit, revision,
  undo, crate, shutters, commands, paths, error text quoted verbatim).
- **No third language, no mixing.** A Vietnamese sentence in a file is a defect;
  an English reply is a defect. Quoted artifacts/messages keep their language.

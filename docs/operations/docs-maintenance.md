# Documentation Maintenance

Last reviewed: 2026-12-02

Scope: the shape of this documentation set, the routing template, the spec system
and the rules for changing any of it. This is the only place that defines them;
`AGENTS.md` applies the template and adds no other rule.

## Shape

| Path | Holds |
|---|---|
| `AGENTS.md` | one-sentence project intro, the domain routing table, one rule |
| `docs/specs/` | normative contracts: what the product must do and how well |
| `docs/architecture/` | how the system is built; no feature behaviour |
| `docs/features/` | one document per user capability, with its contract and gaps |
| `docs/design/` | visual language and enforced UI invariants |
| `docs/platforms/` | per-OS build, packaging, backend, profiling and limits |
| `docs/operations/` | how to work: workflow, verification, hosts, git, permissions, docs, skills |
| `docs/reference/` | look-up material: product inventory, roadmap, quality, measured rows, tooling, release |
| `docs/evidence/` | dated receipts, measurements and investigation history |
| `docs/adr/` | recorded architecture decisions |
| `docs/archive/` | history: superseded plans, delivery logs, dated receipts |

Rules:

- One concern per file. If a document needs a "miscellaneous" section, it is two
  documents.
- Current documents describe current truth only. Dated run logs, delivery records
  and superseded plans belong in `docs/archive/`.
- No duplication, and one canonical location per fact: state it once in its owning
  document and link to it. A second copy must say it is a summary and link back.
- Every current document under `docs/` starts with a title and
  `Last reviewed: YYYY-MM-DD`. Repository-policy files outside `docs/`
  (`README.md`, `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, the pull
  request template, a fixtures provenance record) keep their own format: they
  are routed and link-checked, but a date stamp on a policy is not a review.
- A fact belongs where its reader is: behaviour and quality → a spec; a decision or
  limit → architecture or an ADR; a procedure → operations; a tool option or
  profiling method → reference or platforms; a number plus its environment →
  reference; a dated session record → evidence.

## Routing

Routing has **two levels**, each answering "what do I read next, and what may I
skip?"

| Level | Files | Answers |
|---|---|---|
| 1 | `AGENTS.md` | which domain does this task belong to? |
| 2 | `README.md` in that domain | which document inside it, and under what condition? |

Then the document itself. **Two levels exactly**: `AGENTS.md` → one domain index →
the page. There is no third.

### Why two and not three

This tree had three, and in one place four (`AGENTS.md` → `platforms/` →
`platforms/<os>/` → `platforms/<os>/performance/profiling.md`). The cost was not the
line count, it was that **a level is a decision an agent has to make without the
information to make it**: the third index asks "which OS sub-task?" of a reader who
opened the OS page precisely because they had already answered that. Measured on a
platform performance task: four reads and three jumps to reach one page, and the
second and third reads each carried routing rows about pages the task never opened.

The rule that keeps this honest: **a domain is one level, and a page is one page.**
When a sub-topic outgrows its page, it becomes its own document in the SAME domain
directory (`docs/platforms/linux.md` and a sibling), not a new directory with an
index. A directory under `docs/<domain>/` is a grouping, never a fifth index —
`docs/specs/features/<feature>/spec.md` needs no index of its own because the domain
index names each spec.

Two consequences that are checked, not asked for:

- `scripts/check_doc_routing.py` fails a domain whose only route is a nested
  `README.md` that nothing routes, and it fails a dated evidence folder with no
  month index (see below).
- A page that would need a third index is a sign the page is too broad. Split the
  PAGE, keep the directory flat.

### Routing entry template

Every routable item (document, tool, skill) gets exactly three fields.

In `AGENTS.md` and nested indexes, the bullet form is:

```
- **Name** — one short sentence on what it covers.
  When: the task situation that makes this the right thing to read.
  Path: `relative/path/to/the/file`
```

In a `README.md` index the same three fields are a table, by descending usefulness:

```
| Name and purpose | When to read | Filepath |
|---|---|---|
| Preview specification — the transport and pacing contract | You are changing anything a user sees while watching | `docs/specs/features/preview-playback/spec.md` |
```

- The name is the concept, not the filename.
- `When` states a task trigger, not a summary of the content.
- `Filepath` is repo-root-relative and must exist. Never write a placeholder, and
  never write a document you have not created.
- An entry describes enough to decide whether to open the target; it must not
  restate the target's content.

### Reading paths

A standard task can be described as a chain of routing links. Keep these as links,
not as a copy of the procedure:

- **Feature implementation or behaviour change**: `AGENTS.md` → `docs/specs/README.md`
  → the feature spec → `docs/features/README.md` → the feature doc →
  `docs/architecture/README.md` if a boundary moves.
- **Bug fix**: `AGENTS.md` → `docs/operations/README.md` → `docs/operations/workflow.md`
  → the owning spec and architecture document → `docs/reference/testing.md`.
- **Performance work**: `AGENTS.md` → `docs/reference/export-performance.md` →
  `docs/platforms/<os>/performance/profiling.md` → the matching component spec.
- **UI/UX change**: `AGENTS.md` → `docs/design/README.md` → the design language and
  the UX invariants → `docs/features/workspace-ui.md` →
  `docs/operations/ui-harness.md`.
- **Platform task**: `AGENTS.md` → `docs/platforms/README.md` →
  `docs/platforms/<os>/README.md` → that OS's profiling document if measuring.
- **Testing**: `AGENTS.md` → `docs/reference/README.md` → `docs/reference/testing.md`
  → `docs/operations/verification.md`.
- **Tool or skill update**: `AGENTS.md` → `docs/operations/README.md` →
  `docs/operations/skills.md` or `docs/reference/tooling.md`.
- **Documentation maintenance**: `AGENTS.md` → this document.

Any task that writes a reply, a commit message or a user-facing string reads
[Language](#language) before its first output; that section is the canonical
statement and nothing else restates it.

### Evidence: written by the day, read by the month

A receipt is written on the day it is earned, so it lives in
`docs/evidence/YYYY-MM-DD/`. It is READ months later, which is why the route to it
is a month index — `docs/evidence/YYYY-MM/README.md` — and the domain index routes
the months, not the 400+ receipts.

This was broken and the gate passed: `docs/evidence/README.md` was one 140 KB table
of 273 rows covering November only, so **55 December receipts — the whole of the
newest work — were reachable from nowhere**. Evidence pages are exempt from
`MUST_ROUTE` on purpose (there are too many, and a receipt is not current truth), and
that exemption was right about the receipts and wrong about the index to them.
`scripts/check_doc_routing.py::audit_evidence_months` now enforces the pairing: a
dated folder without a month index fails, and a receipt the month index does not
list fails.

A month index is a MAP, not a summary. A row carries the receipt's name and the
situation that makes it the right page to open — nothing about what it found. The
old rows restated whole receipts (median 374 characters, longest 2 122), which is
the duplication the two-level rule exists to prevent: the answer belongs on the page,
and the index says only when to open it.

## Specifications

`docs/specs/` holds the normative contract: what the product must do, for whom, and
how well — not a description of the current code. `docs/specs/README.md` carries the
template, the rules and the status catalogue; read it before writing one.

A spec and its feature document are different documents: the feature document
explains what a capability is and how to use it, the spec states what must hold and
which test proves it. Neither may become a second copy of the other.

Status labels are mandatory and public: `READY`, `DRAFT`, `NEEDS_EVIDENCE`,
`NOT_STARTED`. An empty heading is never a finished spec; list it honestly in the
catalogue instead.

## Spec-first engineering

1. **Before code**: read `AGENTS.md`, route to the owning spec, compare the request
   against that spec, the architecture, the current behaviour and the tests. If the
   spec is missing, thin or wrong, improve it first and say why.
2. **While coding**: the implementation follows the spec. A divergence needs
   evidence and an explicit spec change, not a quiet adjustment. Never lower a
   requirement, delete an acceptance criterion, drop an edge case or relax a quality
   target so the current code can pass.
3. **After coding**: map the result to every requirement and acceptance criterion and
   run the test that proves it. A passing test that does not cover the requirement is
   a recorded test gap, not a pass.

The work loop that applies this is
[workflow.md](workflow.md); the evidence classes are in
[verification.md](verification.md).

## When you change documentation

1. Edit or add the file in the correct directory above, and give it a title and
   `Last reviewed`.
2. Add or update its routing entry at every level that owns it — `AGENTS.md` only
   when it opens a new domain, otherwise the `README.md` of its domain.
3. Add it to `in_scope` in `scripts/check_doc_freshness.sh` when it makes current
   claims.
4. Add it to `required_files` in `scripts/check-repo.sh` when it is a core document.
5. Fix every relative link that pointed at a moved file, including links from
   scripts, skills and other documents.
6. Run `bash scripts/check-repo.sh`. It runs the link, freshness and claim gates.

Do not add a second rule to `AGENTS.md`, and do not restate operational rules there
— put them in the owning operations document and route to it.

## Gates

| Gate | What it proves |
|---|---|
| `scripts/check_doc_links.py` | every relative link in tracked Markdown resolves |
| `scripts/check_doc_freshness.sh` | every current-claim document carries a recent review date |
| `scripts/check_claims.py` | claim records are well formed and resolve to a real commit |
| `scripts/check_doc_routing.py` | every routing entry points at a real file, every current document is reachable from `AGENTS.md`, `AGENTS.md` stays a routing page |

Archived material is excluded from link and freshness checks: history keeps its
original paths and dates.

Two groups are routed but stay out of the freshness scope, on purpose:

- **Satellite catalogues.** `tooling/or-agent-workspace/` and
  `tooling/dsh-or-skills/` are routed from the repository tree, but their indexes
  use paths relative to their own roots because they ship or install as units.
  They are reviewed when their own contents change, not against this repository's
  window.
- **Peripheral repository files.** `SECURITY.md`, `.github/PULL_REQUEST_TEMPLATE.md`
  and `crates/or_media/tests/fixtures/README.md` are routed so an agent can find
  them, but they state a policy, a form and a provenance record rather than a
  current product claim. Adding a review date to them would be a date stamp with
  nothing to review, so they are excluded instead of back-dated.

Excluded here does not mean unverified: every routed path is still checked for
existence by `scripts/check_doc_routing.py`.

## Language

The canonical language rule. No other document states it; the ones that need it
link here.

- **Conversation and reasoning are Vietnamese.** The owner writes, reads and
  reviews in Vietnamese, so every reply to the owner — and the reasoning that
  leads to it — is Vietnamese prose. `docs/operations/*` reports, commit
  summaries pasted into a reply and review notes all follow it.
- **Every artifact is English, and only English.** Code, comments, identifiers,
  commit messages, documentation, changelog entries, test and fixture names,
  evidence records, UI copy and every other committed file are written entirely
  in English. A Vietnamese sentence inside a file is a defect, not a style
  choice; so is an English reply.
- **Technical terms stay English inside Vietnamese prose** so they remain
  searchable: `commit`, `revision`, `undo`, `crate`, `shutter`, a command name, an
  error message or a file path is quoted, never translated.
- **No third language and no mixing.** A reply does not switch to English to
  quote a rule, and a file does not carry a Vietnamese comment. A quoted
  artifact keeps its own language; a quoted user message stays verbatim.

# Change Workflow

Last reviewed: 2026-11-26

Scope: the path from a requested outcome to a verified local increment. Read the
specification, feature and architecture documents that own the area, not all of
them.

## Work loop

1. **Inspect the checkout.** One call answers this: `bash scripts/repo_state.sh`
   prints branch, HEAD, upstream ahead/behind, changed paths, untracked paths
   and worktrees. Preserve unrelated work and user data; do not spend separate
   round trips on `git status`, `git log` and `git diff` to learn the same
   thing.
2. **Pick the blocker and read its contract.** Use
   [reference/roadmap.md](../reference/roadmap.md) for the owner-selected focus and
   the user's requested journey for the acceptance target. Route from
   `AGENTS.md` to the owning specification in `docs/specs/` and open only the
   documents that area actually needs.
3. **Inspect the real implementation.** Use CodeGraph before searching or reading
   indexed source; trace callers and reuse the existing command, media and render
   paths.
4. **Make the smallest complete change.** Keep project mutations in the
   Rust-owned validated command path, preserve revisions/undo/recovery, and add
   the smallest useful regression guard.
5. **Exercise the affected path.** For user-visible work, build and run the real
   macOS app with an isolated profile, observe the interaction and the resulting
   project state, and inspect exports independently. See
   [local-macos.md](local-macos.md) and [ui-harness.md](ui-harness.md).
6. **Report and commit.** State checks, build, source revision, artifacts and
   anything unverified; commit one coherent verified increment. See [git.md](git.md).
   The report is Vietnamese because the owner reads it there; the commit message
   and every file it touches are English. The rule and its reasons are in
   [docs-maintenance.md](docs-maintenance.md#language).

## Cross-platform delivery loop

The product is one codebase on three desktops. A feature is added once, in
shared Dart presentation over the Rust core, and lands on macOS, Windows and
Linux together; only the platform seam may branch. Verify locally on every
machine reachable in the session (this MacBook, `ssh debian`, `ssh win11`) —
build, the full test suite and the benchmark rows — before any hosted action.

**One pull request, one CI run, one public release.** Do not open a PR to see
whether CI passes: a draft PR costs a full matrix and pushes verification into
a queue. A gate that silently shrinks its own scope counts as broken: if a check
runs fewer files on one host than another, fix the check rather than accepting the
green. Finish the local work, run the local gates, then open a single PR whose
CI run is the release run. A hosted failure at that point is a bug in the local
gates and is fixed by extending them, not by re-running CI repeatedly.

## Spec first

A specification is the contract a change is judged against, so it is read before
the code and improved before it is implemented.

- **Before**: compare the request with the owning spec, the architecture, the
  current behaviour and the existing tests. If the spec is missing, thin or wrong,
  improve it first — clearer, more precise, more complete, better testable — and
  say why. If a product decision is needed and cannot be inferred safely, record it
  as an open decision instead of inventing behaviour.
- **During**: the implementation follows the spec. Code that disagrees with the
  spec is not automatically right because it runs. A deliberate contract change
  needs evidence and a stated impact; a spec edit must never hide a regression or a
  quality drop. Never lower a requirement, delete an acceptance criterion, drop an
  edge case or relax a target so the current implementation passes.
- **After**: walk every requirement and acceptance criterion, run the test that
  proves the behaviour rather than a test that the code does not crash, and record
  any requirement with no covering test as a test gap.

A change is done when the spec is current, the implementation matches it, the
acceptance criteria are verified, the important edge cases are covered, no quality
or behaviour regressed, and the routing and documents are updated. The template,
status labels and catalogue are in [specs/README.md](../specs/README.md); the
evidence classes are in [verification.md](verification.md).

## One call per question

Measured over 84 recorded sessions, 99.7% of agent steps carried exactly one
tool call, and the same evidence was re-derived again and again: 18% of bash
calls were a file read, 17% an rg search, 83-88% of reads hit a file already read in
the same session, 33% of test runs had no edit between them, and a quarter of
one session's steps were spent polling a background job. None of that is a
missing capability; it is work done in more steps than it needs.

- **Batch independent commands into one call.** `git status`, `git log -1` and
  `git diff --stat` are one `bash` invocation, not three sequential ones. A
  search loop that needs three rg searches is one command with three patterns.
- **Ask once, then wait.** A background job is not progress: prefer a command
  that finishes inside the call, or wait on the job whose result you actually
  need. Re-polling a job that has not finished cannot make it finish.
- **Re-run a gate only after a change it can see.** The gate verdict is a
  function of the tree; with an unchanged tree it is the same answer at full
  cost. `scripts/check-repo.sh` already includes the doc, claim and dependency
  gates, so its output is the answer, not a prelude to running them again.
- **Keep the last answer instead of re-reading the file.** A file read earlier
  in the session is in context; a second read of an unchanged file is pure
  cost. Re-read only when the file changed, or when the earlier answer is
  genuinely gone.
- **Start from the index.** `codegraph` answers "where is this and who calls
  it" in one query, and the domain README tables in `docs/` answer "which
  document owns this" without a repository-wide rg search.

The measure of a step is not whether it produced output but whether it changed
what the next step will do.

## Repair discipline

After two speculative fixes for the same failure, stop editing. Write down the
observed result, the expected result, the evidence and the attempts, then run a
check that distinguishes the hypothesis before touching code again.

## Editing-state rules

- Rust owns canonical project state and history; Flutter owns presentation and
  bounded read models.
- Queries, playback and rendering are runtime activity, not mutations.
- Preserve exact timeline time, revision checks, explicit save, recovery and
  compatibility with existing project files.
- Before changing an interaction, identify its command, UI callers, undo
  behaviour and existing tests.

## Architecture change discipline

Do not introduce a second editing engine, service, database, orchestration layer
or agent hierarchy. Significant, hard-to-reverse changes belong in an ADR under
`docs/adr/` with measured evidence.

## Related

- [verification.md](verification.md)
- [permissions.md](permissions.md)
- [reference/roadmap.md](../reference/roadmap.md)

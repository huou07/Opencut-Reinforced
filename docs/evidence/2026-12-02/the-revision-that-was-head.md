# The revision that was HEAD

**Date:** 2026-12-02
**Defect:** the capability matrix's header said `Revision audited: HEAD.` — which claims nothing —
while line 201 of the same file said `Revision audited: bf1b6c67`.

## Why it matters

Every row in that file is a claim about behaviour at a revision: *this capability works, and here is
what it still lacks*. The header names the revision the audit was done against. `HEAD` means
"whatever the reader has checked out", so it cannot be used to decide whether a row was reviewed
against the code it describes.

That is not hypothetical here: the matrix was **demoted and re-promoted** several times in this
session (Rive went EXISTING_GOOD → PARTIAL → EXISTING_GOOD; rows 233/234 were promoted after a
measurement contradicted the plan). A reader trying to work out whether a given row predates a fix
has one field to answer with, and it said `HEAD`.

## The two claims disagreed

The header was rewritten to `HEAD` in `a9292d21` when every row was closed. The closing note at the
foot of the same file kept a pinned sha — `bf1b6c67` — describing the same audit. Two statements
about one audit, one of them unfalsifiable.

The header now names the commit and says why a bare `HEAD` is not a revision.

## The lane

`the_audited_revision_is_a_commit_rather_than_the_word_head` in
`crates/or_core/tests/matrix_shape.rs` requires the `Revision audited:` line to carry at least seven
hex characters and to not be `HEAD`.

**Proven red** by restoring the old header:

    the audited revision must name a commit, not `HEAD`: Revision audited: HEAD. ...

## What this does NOT claim

- The lane checks the SHAPE of the claim, not its truth. Nothing verifies that the named sha is the
  revision the rows were actually reviewed against — that would need a per-row record, and this
  file does not keep one.
- `Last reviewed:` is still a bare date with no revision beside it, and nothing checks that it is
  recent relative to the rows that changed.

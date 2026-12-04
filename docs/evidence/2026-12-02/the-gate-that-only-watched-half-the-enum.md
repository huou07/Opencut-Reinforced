# The gate that only watched half the enum

**Date:** 2026-12-02
**Defect:** `REVISION_CONFLICT` had no sentence, and the gate that exists to catch exactly that
could not see it.

## What a person saw

A stale window — the commonest way an edit is refused when two surfaces touch one project —
showed the engine's own prose: **"expected project revision is stale"**. That names a concept and
not a cause: nothing says *something else saved first*, and nothing says *nothing you did was
lost*.

## Why the gate missed it

`crates/or_app_bridge/tests/refusal_sentences.rs` compares the app's sentence table against the
codes the engine can return, and its reader had this filter:

    .filter(|name| name.starts_with("Timeline") || name.starts_with("Media"))

That was true of the codes that existed when it was written. Commands have since grown shader
add/update/remove, bus edits, sequence edits, recoverable storage failures — and
`RevisionConflict`, which is not a timeline or media code at all because the revision check runs
BEFORE any command dispatches.

So the gate was correct about half the enum and silent about the other half, and the half it was
silent about is where the stale-window refusal lives.

## The fix

The filter now accepts **every** code. Two exclusions remain and are named rather than filtered
silently: `MediaDecodeFailed` is a preview-banner code, and `InvalidArguments`…

## And the second half: `INVALID_ARGUMENTS` had no sentence either

The commonest refusal in the engine. It is the FALLBACK for a malformed envelope, so it is right
about what it describes and useless to a person — "operation arguments are invalid", naming none
of nine fields. Where a refusal CAN name its field it now gets its own code (a marker time, a clip
start, a split point, and this week a clip duration); `INVALID_ARGUMENTS` is what remains, and it
now says the honest thing instead of borrowing the engine's phrasing.

## The parser bug the widening exposed — twice

First widened run reported **fifty-four missing codes**, all of them `///`: the variant reader
strips four spaces and takes the first token, and a doc comment sits at the same indent as a
variant. The prefix filter had been excluding them by ACCIDENT, because `///` starts with none of
`Timeline`/`Media`. Widening the filter removed the accident. Doc comments and attributes are now
excluded on purpose.

Two rounds, because the first fix was applied and then the SAME failure was reported once more —
one real code (`REVISION_CONFLICT`) plus the noise, and I only read the noise the first time.

## Proven red

With the sentence removed, the gate answers:

    a person would read the engine's own words for ["REVISION_CONFLICT"]
    test result: FAILED. 3 passed; 1 failed

## What this does NOT claim

- Only the app's ONE table is checked. The preview banner owns its own codes and is not read by
  this gate.
- The widened filter makes the gate stricter, not complete: a code added to a DIFFERENT enum
  (the IPC protocol's, for instance) is still outside it.

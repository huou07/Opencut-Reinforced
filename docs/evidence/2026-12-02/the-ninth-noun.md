# The ninth noun

**Date:** 2026-12-02
**Defect:** `or timeline` with no action said "expected a timeline action" and named none.

## What a person saw

    $ or timeline
    expected a timeline action

Every sibling noun answers the same mistake with the list:

    $ or project
    expected project create, audit, receipt, summary, rename or save
    $ or motion
    expected motion validate, inspect, evaluate, layout, audit, render, from-code, …

`timeline` is the noun with the MOST verbs — 58 of them — and it was the one that told a person
there was an action to name and left them to guess.

## Why the lane did not catch it

`crates/or_cli/tests/commands.rs` holds `every_dispatchable_verb_is_documented`, and it already
asserts the no-action sentence names every verb:

    assert!(
        text.contains(verb),
        "or {noun}'s no-action sentence omits {verb}"
    );

It runs over a table of nouns. There were NINE entries in that table and `timeline` was not one
of them — so the assertion was never asked about the noun with the most to name. The lane was
correct and its reach was a hand-written list, which is the same shape as the sentence-table gate
that only read codes beginning `Timeline` or `Media` and the enum-member count that pinned the
old answer.

## The fix

Two halves, and the second is the one that matters:

1. `run_timeline` builds its sentence from `TIMELINE_ACTIONS` through `join_actions`, the same
   helper every sibling uses — so the sentence cannot disagree with the verbs it describes.
2. `timeline` is the tenth entry in the surface table, with all 58 verbs copied from
   `TIMELINE_ACTIONS`.

**Proven red** by reverting the sentence:

    or timeline's no-action sentence omits tracks
    expected a timeline action

## What this does NOT claim

- The list is now complete for the ten nouns in the table; it is not proof that a tenth noun did
  not exist. Counting verbs per noun against the `match` arms in `commands.rs` would be the
  stronger check, and it is not what this lane does.
- `record` and `transcribe` answer `unknown command`, which is a different surface (they are not
  nouns at all — they were never registered).

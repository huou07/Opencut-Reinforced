# One list per noun

**Date:** 2026-12-02
**Defect:** eighteen nouns spelled their own verb lists in the "unknown action" refusal, next to a
constant that already held the same words.

## The shape

A noun's verbs lived in `*_ACTIONS`. Three things needed them: the dispatch `match`, the
no-action sentence, and the unknown-action sentence. The first went through the constant; the
last two were written out by hand, in the same file, a few hundred lines apart.

Measured: **fourteen** top-level nouns and **four** second-level ones (`assets user`,
`effects presets`, `effects transitions`, `motion asset`) had a hand-written list. Four of the
fourteen had already been templated when the same problem was noticed for a different reason; the
other ten had not.

**Two live disagreements came out of it**, both from the same morning:

- `workspace`'s sentence named `inspect, scan, group, add, fork or session` — in an order the
  constant did not use, and reading as though `session` were last in the table.
- `motion asset`'s sentence named `list, validate, save, instantiate, insert, remove or import`
  while the dispatch arms were `list, validate, save, instantiate, remove, import, insert`. Both
  lists contain the same seven words in different orders, so nothing a person could act on was
  wrong — and nothing would have told anyone if one had gone missing.

## The fix

All eighteen now go through `join_actions(&*_ACTIONS)`. Four constants are new
(`ASSETS_USER_ACTIONS`, `EFFECTS_PRESETS_ACTIONS`, `EFFECTS_TRANSITIONS_ACTIONS`,
`MOTION_ASSET_ACTIONS`) because those second-level nouns had no table to read.

## The lane

`no_noun_sentence_spells_a_verb_list_of_its_own` reads `commands.rs` and rejects any refusal whose
sentence begins `unknown … action; expected ` and does not end at the `{}` placeholder. It is a
SOURCE check rather than a behaviour check on purpose: a hand-written list that happens to be
correct today is exactly the thing that drifts, and a behaviour check cannot see it.

**Proven red** by reverting one sentence to its literal:

    these refusals spell a verb list instead of using join_actions(&*_ACTIONS):
    ["unknown effects presets action; expected list, save or delete"]

## A wrong extraction, recorded because it nearly became a wrong table

My first scrape of the transition-preset arms collected `in` and `out`, because those are arms of
an INNER `match` — which transition slot to write. A table built from that scrape would have had
six verbs, two of which are not actions, and the refusal would have told a person to type
`or effects transitions in`. The check that caught it was printing the extracted list and reading
it, not any assertion.

## What this does NOT claim

- The lane checks that a sentence is TEMPLATED, not that the constant is complete. A verb in the
  `match` and missing from the constant still passes this lane and still escapes the other one —
  that direction is unchecked, and it is named in the neighbouring page too.
- The second-level tables were written by reading their `match` arms today. If an arm is added
  without the constant, nothing notices.

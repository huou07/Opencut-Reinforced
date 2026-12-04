# The table that was copied by hand

**Date:** 2026-12-02
**Defect:** the lane that checks "every dispatchable verb is documented" held a COPY of the noun
and verb tables, and the copy had drifted in two places.

## What the drift was

The lane's own comment said it:

    // `(noun, verbs)`, verbatim from the dispatch tables.

Verbatim means copied, and by the time I read it:

- the list held **nine** nouns while the binary dispatched **fourteen**, so `or lut --help`
  answered `no help for \`or lut\`` with nothing failing;
- its `composition` entry listed **eight** verbs while `COMPOSITION_ACTIONS` had **eleven**, so
  `composition render`, `render-status` and `cancel-render` were never checked at all.

Both were fixed by hand in the previous two commits — and fixing them by hand is what made the
shape obvious: I was editing a copy to match a source I could have read.

## What it reads now

- The noun list comes from `is_semantic_command` in `main.rs`.
- Each noun's verbs come from its `*_ACTIONS` constant in `commands.rs`.

So the lane asks the question of the FILES rather than of a copy of them, which is the same move
the sentence-table gates next door make and for the same reason.

Two nouns in `is_semantic_command` are not nouns with verbs: `commands` and `queries` print the
catalogs and take no action word. They are excluded BY NAME — not by "has no verb table" — so a
real noun whose table went missing is still a failure. That distinction cost one red run to find:
the first version reported `or commands is dispatched and no commands's verb table was found`,
which is true and useless.

## Proven red

Removing `or composition render`'s usage line from the help block:

    `or composition render --help` failed with exit status: 2: no help for `or composition render`

That line was in the table and never checked before, because the copy stopped at `remove`.

## What this does NOT claim

- The lane reads the CONSTANT, not the `match` arms. A verb added to a `match` without being
  added to its `*_ACTIONS` constant would still escape — and the constant is what the no-action
  sentence is built from, so that failure would show as a person being told a verb does not
  exist while it works. Nothing checks that direction.
- Three of the fourteen constants were added by me in the previous commit purely so this lane
  could read them (`lut`, `history`, `recovery`, `session`). Their existence is not evidence that
  the pattern was universal before.

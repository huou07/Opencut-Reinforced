# The flag that was right next to it

**Date:** 2026-12-02
**Defect:** a wrong flag was refused with `unknown option: --project` and nothing else, while
`Options::parse` held the whole list of flags the verb accepts three lines above the refusal.

## What a person saw

    $ or composition render-status --project p.orproj
    unknown option: --project

The verb takes `--attach` and `--job`. Both were in hand. Every verb takes a different set — that
is why a person types the wrong one — and this is the **commonest refusal in the CLI**, because it
is what a person meets while learning the tool.

Now:

    $ or composition render-status --project p.orproj
    unknown option: --project; this action takes --attach, --job

## Why it is not only cosmetic

The verbs that need a SESSION (`composition render`, `render-status`, `cancel-render`,
`history undo`, `session describe`) all take `--attach` and none take `--project`, and a person
holding only a project file reaches for `--project` first. The old sentence confirmed the mistake
without naming the correction, so the next attempt was a guess. The probe that made it concrete:

    composition render-status --project P   -> unknown option: --project
    composition render      --project P     -> unknown option: --project
    history undo            --project P     -> unknown option: --project
    session describe        --project P     -> unknown option: --project

Four verbs, one silence, four different correct answers.

## The fix and its limit

`Options::parse_with` now appends the sorted, de-duplicated set of the flags it was told the verb
accepts, and says `this action takes no options` when the set is empty rather than trailing an
empty list.

**Lane** `a_wrong_flag_is_refused_with_the_flags_the_verb_takes` checks three verbs whose option
sets differ (`composition render-status`, `history undo`, `export start`), so one fixture cannot
pass by accident. **Proven red** by restoring the old sentence:

    or ["composition", "render-status"] must name --attach as one it takes: unknown option: --not-a-flag

## What this does NOT claim

- The list is the flags THIS CALL SITE passed. A verb whose caller forgets to declare a flag it
  later reads would advertise a shorter list than it honours — and no lane compares the declared
  list against the options each arm actually reads.
- `--json` is accepted by every verb and is not in these lists, because it is passed separately.
  A person told "this action takes --attach, --job" who then types `--json` will find it works;
  the sentence is a hint, not a contract.

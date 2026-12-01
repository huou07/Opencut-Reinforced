# The nouns the lane never asked about

**Date:** 2026-12-02
**Defect:** `or lut --help` answered `no help for `or lut`` — a noun with three dispatchable verbs
and no documentation anywhere.

## How it surfaced

Chasing the previous defect — `or timeline` naming no verbs — the fix was to put `timeline` into
the surface table of `every_dispatchable_verb_is_documented`. While editing that table I counted
the nouns the binary actually dispatches against the nouns the table held, and found **four**
missing: `timeline`, `lut`, `history`, `recovery`. `session` was missing too.

Adding them one at a time is what produced the finding, in this order:

1. `timeline` — no verb list in its refusal. Fixed by building the sentence from
   `TIMELINE_ACTIONS` like every sibling.
2. `lut`, `history`, `recovery`, `session` — each wrote its list as a LITERAL inside the refusal
   (`"expected lut list, import or remove"`), so the sentence could disagree with the dispatch
   table the moment a verb was added. All four now build from a constant through `join_actions`.
   `recovery` and `session` changed wording as a side effect: `status, apply, or discard` became
   `status, apply or discard`, matching what the shared helper produces everywhere else.
3. `lut` had **no help block at all**. `or lut --help` failed with exit 2. Its three verbs were
   reachable and undocumented — no usage line, no options, nothing in `or --help`.

## The three halves of the fix

- Four literal sentences replaced by four constants (`LUT_ACTIONS`, `HISTORY_ACTIONS`,
  `RECOVERY_ACTIONS`, `SESSION_ACTIONS`) used through `join_actions`.
- Three usage lines added to the help block for `lut`.
- The surface table in `crates/or_cli/tests/commands.rs` grew from nine nouns to **fourteen**, so
  the lane that checks "every dispatchable verb is documented" now asks about every noun the
  binary dispatches.

## Proven red, three ways

| Reverted | The lane answered |
|---|---|
| `timeline`'s sentence | `or timeline's no-action sentence omits tracks` |
| `lut`'s usage lines | `or lut --help` failed with exit status: 2: `no help for `or lut`` |
| (whole table) | the previous nine-noun version passed while three nouns were unreachable to help |

## What this does NOT claim

- The table is complete for the fourteen nouns it now lists, which is not proof there is no
  fifteenth. The stronger check — counting verbs per noun against the `match` arms in
  `commands.rs` — is not what this lane does, and a noun added to `main.rs`'s dispatch list
  without being added here would still pass.
- `record` and `transcribe` answer `unknown command`. They are not nouns; they were never
  registered, and this change does not add them.

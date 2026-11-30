# Every noun that lied about its surface

Date: 2026-11-30
Host: Debian 13.

## What was wrong

The previous commit fixed `or motion` and `or effects`. Auditing the rest the same way found **five
more nouns with the same drift**:

| Noun | Its refusal named | It actually accepted |
|---|---|---|
| `or project` | create, summary, rename, save — **4** | 6 (`audit`, `receipt` missing) |
| `or media` | probe, list, add, relink, remove — **5** | 8 (`missing`, `get`, `clean-audio` missing) |
| `or workspace` | inspect, scan — **2** | 6 (`group`, `session`, `add`, `fork` missing) |
| `or export` | start, status, cancel — **3** | 4 (`formats` missing) |
| `or assets` | correct — 6 | 6 |

`or workspace` was the worst: it told a person two thirds of the command did not exist. `or project`
and `or media` were only reachable from `--help`, which is a documentation read rather than an
answer; a person who typed the noun alone got a shorter list than the program.

## The fix

Six constants, one per noun, each built into every sentence through `join_actions`:

`PROJECT_ACTIONS`, `MEDIA_ACTIONS`, `WORKSPACE_ACTIONS`, `EXPORT_ACTIONS`, `ASSETS_ACTIONS`,
`CAPTIONS_ACTIONS` — plus the `MOTION_ACTIONS` and `EFFECTS_ACTIONS` from the previous commit.

The lane `every_dispatchable_verb_is_documented` grew from two nouns to **eight**, with each verb
list copied verbatim from its dispatch table.

## The sabotage that stayed GREEN, and what it taught

The first attempt asserted the fix by editing `EXPORT_ACTIONS` to drop `formats` — and the lane
**passed**. Two reasons, both worth recording:

1. The array is formatted on ONE line, so a sabotage written against the multi-line shape silently
   matched nothing and changed nothing. **A sabotage that does not apply is indistinguishable from a
   sabotage that cannot be seen** — the check has to confirm the edit landed.
2. Once it did apply, the lane failed with exactly the sentence it should:
   `or export's no-action sentence omits formats`.

## What is NOT claimed

`or tools`, `or session`, `or composition` and `or recovery` are still covered only by the older,
weaker lane. `tools` takes no action at all (it prints status), so it has no surface to drift;
`session` and `composition` were audited by hand here and their sentences are correct. Extending the
lane to them would embed three more lists for no demonstrated defect — worth doing the day one
drifts, not before.

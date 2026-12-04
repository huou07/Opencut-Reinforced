# The flags a usage line printed

Date: 2026-11-27
Lane: `crates/or_cli/tests/commands.rs::every_flag_a_timeline_usage_line_prints_is_a_flag_that_verb_accepts`
and `::every_flag_a_timeline_verb_accepts_is_a_flag_its_usage_line_prints`
Criterion: AC12

## What the previous round left behind

Fixing the verb lists left the same question unasked one level down. A verb's
`--help` line is hand-written text in the one static block `crates/or_cli/src/main.rs`
prints, and the flags the parser accepts are a separate literal in
`crates/or_cli/src/commands.rs`. Nothing compared them.

That is the same shape as the verb lists, and it had the same result: four flags
printed on lines whose verbs refuse them, and three flags accepted by a verb whose
line prints none of them.

## What a survey found

The probe parses every `or timeline <verb> --help` line for `--flag` names and asks
the binary about each one **alone**, with no value:

```
or timeline tracks --limit      -> unknown option: --limit
or timeline markers --limit     -> --limit requires a value
```

The distinction is the whole technique. My first survey passed a `0` after each
flag, which made the token after a boolean flag the unknown one, and it reported
22 contradictions of which 18 were the probe's own fault. Naming the flag by itself
lets the parser answer on the NAME: `unknown option: --limit` means it does not know
the flag, `requires a value` or the missing-project refusal means it does.

| verb | printed | actually |
|---|---|---|
| `tracks` | `[--offset N] [--limit N]` on the line it shares with `markers` | accepts neither; `timeline.tracks` calls `parse_empty_arguments`, while `markers` really paginates |
| `roll-clip` | `--edge start|end --to NUM/DEN` — the shape of its neighbour `trim-clip` | rolls a shared boundary by a signed `--delta` |
| `set-clip-visual` | none of `--bypass`, `--clear-effects`, `--preset` | accepts and uses all three |

## Why the second direction is the worse one

`set-clip-visual --preset NAME` applies a saved look, which is what the effects
guides tell a person to do. The flag worked the whole time. The only way to discover
it was to guess the word.

A usage line that promises too much fails loudly: the caller tries the flag the help
named and gets `unknown option`. A flag the line omits fails silently, in the
direction that matters — the capability exists and nobody can find it. The verb-list
round argued the same thing about `plan`, and this is the same argument with a
smaller unit.

## What shipped

- `crates/or_cli/src/main.rs`: the `tracks|markers` line split in two, so `tracks`
  stops promising pagination. `roll-clip`'s line states `--delta`. `set-clip-visual`
  gained `[--bypass KIND] [--clear-effects] [--preset NAME]`. `follow-motion` and
  `steady-shot` gained `--attach`.
- Two lanes over all 48 timeline verbs, both reading the shipped OUTPUT.
- AC12 in `docs/specs/features/agent-workspace/spec.md` with its mapping row.

## What `--attach` on `follow-motion` was, and why there is no exception list

`or timeline follow-motion --attach DESCRIPTOR --clip ID` is accepted by the parser
and then refused with a sentence — following a picture needs the decoder, which only
the running application holds. That is more useful than `unknown option`, so the
behaviour stays and the line now documents the flag it accepts.

A lane with an exception list for the one case it ships with is a lane that will grow
another exception each time someone hits it. There is no exception list here.

## The parallel version

The second lane asks a few thousand questions of a binary that has to start for
each one. Serial it took **53 s**; at eight workers, **4 s**. The first version ran
every candidate on one thread because that was the shape that came to mind, and a
slower suite is a suite that gets skipped.

## Proven red

| mutant | result |
|---|---|
| the shipped text, before the fix | `or timeline tracks documents --offset and refuses it` (plus `--limit`, `roll-clip --edge`, `roll-clip --to`) |
| `[--limit N]` put back on the `tracks` line | `documents --limit and refuses it` |
| the three `set-clip-visual` flags removed from its line | `accepts --bypass and never prints it` plus `--clear-effects`, `--preset` |

## What this does NOT establish

- It covers `or timeline` only. The other nouns' verbs have their own flag literals
  and their own lines; the verb-list lanes cover their verb NAMES, not their flags.
- It cannot tell a flag the parser accepts from a flag that does anything. A verb
  that parses `--frobnicate` and ignores it passes both lanes.
- It proves the line and the parser agree, not that the line reads well. The
  `set-clip-visual` line is now over 200 characters and is a worse thing to read
  than it was; splitting it is a separate question.

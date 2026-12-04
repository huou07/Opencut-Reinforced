# Verbs the program accepts and never mentions

Date: 2026-11-30
Host: Debian 13, pinned FFmpeg 8.1.3.

## What was wrong

Three drifts, all in the CLI's own description of itself:

| What a person typed | What the program said | Verbs it actually accepted |
|---|---|---|
| `or motion` | "expected motion validate or motion inspect" | **12** |
| `or effects` | "expected effects list or effects preview" | **6** |
| `or motion publish --help` | "no help for `or motion publish`" | the verb works |

The first two are the same defect as the timeline's own drift, found a month earlier: a refusal
sentence written out by hand beside a dispatch table written out by hand. `or motion` told a person
that eight of its twelve verbs did not exist — and `publish`, the one that validates, saves to the
library, renders, imports and inserts in a single call, was **documented nowhere at all**, so the
only way to discover it was to read the source.

## Why the existing lane missed it

`crates/or_cli/tests/commands.rs::every_noun_help_and_refusal_name_the_same_surface` already
existed, and it is a good lane: it parses `--help`, then requires every documented verb be
dispatchable AND named in the refusal.

It missed all three because it compares the help against the refusal, and the two had drifted
**the same way**. `or motion --help` documented ten of twelve; the refusal named two; the lane
checked that the refusal named the ten it knew about, which it did. A verb that is in neither the
help nor the refusal is invisible to a comparison of the help and the refusal.

## The fix, in two shapes

1. **One constant per noun**, as `TIMELINE_ACTIONS` already had it: `MOTION_ACTIONS: [&str; 12]`
   and `EFFECTS_ACTIONS: [&str; 6]`, and every sentence — the no-action refusal, the
   unknown-action refusal, and the help's own summary — is built from it by one helper,
   `join_actions(&[&str]) -> String` (`a, b or c`).
2. **`publish` documented**, with its real option list read from its `Options::parse` call rather
   than invented.

## The new lane

`every_dispatchable_verb_is_documented` embeds `(noun, verbs)` copied **verbatim from the dispatch
tables** and asserts three things per verb: the noun's help block names it, `or <noun> <verb>
--help` answers, and the noun's no-action sentence names it.

The embedded list is the point. A lane cannot ask a binary which verbs it dispatches, so the list
is the SPEC of the surface — and a verb added without a line of help is exactly what must fail.
When this lane goes red the fix is a help line or a deleted arm, never an edit to the array to
match the code.

**Proven red** by deleting `publish`'s help line:

```
or motion publish is dispatchable but undocumented; the help block omits it
```

## What is NOT claimed

The array covers `motion` and `effects`, the two nouns this slice found drifted. `project`, `media`,
`workspace`, `export`, `assets` and `composition` are covered by the OLDER lane, which is weaker
for the reason above — it cannot see a verb missing from both halves. Extending this one to every
noun means embedding eight more verb lists, which is worth doing and is not this slice.

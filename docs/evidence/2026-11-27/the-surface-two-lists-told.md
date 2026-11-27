# The surface two lists told

`Last reviewed: 2026-11-27`

`TIMELINE_ACTIONS` (`crates/or_cli/src/commands.rs:4908`) carries this comment on
itself:

> Every timeline verb this build accepts. `--help` and the unknown-action error
> both name the same list so a caller never sees a partial surface.

Neither half was true.

The help block belongs to `crates/or_cli/src/main.rs`, not to this constant, and
the block documented **48** timeline verbs. The `match` in `run_timeline`
dispatches **48**. The constant held **44**.

## What the gap was

| source | count | missing from it |
|---|---|---|
| `or timeline --help` | 48 | — |
| `match action` arms | 48 | — |
| `TIMELINE_ACTIONS` | 44 | `add-keyframe`, `clear-animation`, `loudness-target`, `plan` |

`plan` is the one that matters. It is the verb the render-plan documentation and
the agent guides send a caller to — `or timeline plan --save FILE` then
`--since FILE` is how an agent asks which frames a re-render would have to redo.
`add-keyframe` and `clear-animation` are how an agent writes an animation, and
`loudness-target` is how it asks for a delivery-target correction.

An agent does not read the spec before it types. It guesses a verb, reads the
refusal, and learns the surface from that sentence. So the sentence was the
smaller list, and the three capabilities above were invisible to exactly the
caller the CLI exists for. This is the same shape as the capability list that
answered three bootstrap ids (`docs/evidence/2026-11-18/capability-discovery.md`):
a discovery surface that under-reports is worse than one that is absent, because
the caller has no way to know it should keep looking.

## The fix

Four verbs added to the constant, in the positions the help block uses:

```
    "set-canvas",
    "loudness-target",
    "set-master",
    ...
    "buses",
    "plan",
    "add-bus",
    ...
    "set-clip-playback",
    "add-keyframe",
    "clear-animation",
    "move-clip",
```

## The lane, and why it reads the output

`crates/or_cli/tests/commands.rs::the_timeline_help_and_its_refusal_name_the_same_surface`:

1. runs `or timeline --help` and parses every `or timeline …` line into verbs,
   splitting the alternations (`tracks|markers`, `insert-text|insert-caption`);
2. for every documented verb, runs `or timeline <verb> --help` and requires
   success — so a documented verb that does not dispatch fails;
3. runs `or timeline nonsense-action` and requires the refusal to contain every
   documented verb, reading **both** stdout and stderr (the sentence goes to
   stderr today; a lane reading one stream would go green again the day that
   moved).

It compares the two THROUGH THE BINARY rather than restating the constant,
because the defect was that two sources of truth disagreed — a lane that read
`TIMELINE_ACTIONS` twice would have agreed with itself.

## Both directions proven red

| mutant | result |
|---|---|
| the constant as it shipped (4 verbs missing) | `a refusal must name the whole surface; it omits ["loudness-target", "plan", "add-keyframe", "clear-animation"]` |
| a help line renamed to `render-plan`, which does not dispatch | the same sentence names `["render-plan"]` — and the first assertion (`or timeline render-plan --help` must succeed) fails first when the rename lands in the documented set |

The second mutant is the one that keeps the fix from inverting the defect: adding
four verbs to the constant fixes today's gap, and the reverse check is what stops
a future help line from documenting a verb nobody wrote.

## The audit the first finding promised

Fixing one refusal is worth nothing if the next noun has the same gap, so the
same comparison was run against every noun with an action list. It found two more:

| noun | documented | refusal named |
|---|---|---|
| `or project` | `create`, `audit`, `receipt`, `summary`, `rename`, `save` | neither `audit` nor `receipt` |
| `or effects` | `list`, `preview`, `presets`, `transitions` | only the first three |

`or project receipt` is the verb the previous round shipped — the one that answers
"what did this delivered file actually render" — and `or project audit` is what
reads a project's integrity findings. Both dispatched; neither was discoverable
from a refusal.

`every_noun_help_and_refusal_name_the_same_surface` now runs the same two-direction
check over `project`, `media`, `motion`, `workspace`, `export`, `assets`, `effects`
and `composition`, through the binary. **Proven red twice**, once per noun:
narrowing the project refusal reports `or project's refusal must name the whole
surface; it omits ["audit", "receipt"]`, and narrowing the effects one reports
`or effects's refusal must name the whole surface; it omits ["transitions"]`.

## What this is NOT

- The audit below covers six nouns and leaves two out. `lut` and `recovery` print
  no help block at all (`or lut --help` and `or recovery --help` answer with the
  global block), so there is no second list to compare them against; their
  refusals are hand-written sentences with nothing to check them. `tools` refuses
  with `unknown tools command` followed by a usage line rather than a verb list.
- A NESTED noun (`or effects presets …`) has no scoped `--help` of its own, so the
  lane cannot ask it the same question. `or effects presets --help` exits 2 with
  `no help for \`or effects presets\``.
- It says nothing about whether a verb's ARGUMENTS are documented. A verb that
  answers its own `--help` can still omit a flag, and the block is hand-written
  text with no schema to compare against.
- The lane counts the parsed verbs (`> 40`), which is a floor against a parser
  that silently matches nothing. It does not pin the number, because pinning it
  would make every new verb edit a test for no reason.

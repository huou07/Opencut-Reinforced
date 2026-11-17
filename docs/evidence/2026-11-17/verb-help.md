# `or timeline insert-clip --help` answered "unknown option: --help"

Part I of the mission asks for help on **every nested verb**. It did not exist: a
verb path with `--help` was parsed as an option by whichever verb it belonged to,
and the answer was `unknown option: --help`. Someone discovering the CLI had two
choices — read a 106-line usage block or guess — which is the state the mission
calls out.

## The change

`help_lines_for(path)` in `crates/or_cli/src/main.rs` selects the usage lines that
begin with the requested verb path. One source of truth: the same static block
`or --help` prints, filtered by prefix. A verb whose line is edited cannot be
documented twice, and there is no second table to keep in step.

Matching is by **whole word** rather than raw prefix, so `timeline set-clip-audio`
does not answer for a hypothetical `set-clip-audios`, and asking about a verb the
CLI does not have returns `None` instead of dumping every other verb. A bare
`or --help` still falls through to the whole block — the first draft of this change
captured it and answered "no help for `or `", which the gate below now prevents.

## Three vacuous assertions in one lane

This lane was written wrong **three times**, and each version passed against a
deliberately broken implementation:

| sentinel used | why it could never fire |
|---|---|
| `or recovery apply` | the block writes `or recovery <status\|apply\|discard>` |
| `or motion validate` | the block writes `or motion <validate\|inspect>` |
| (a broken filter that was *more* restrictive) | the mutant kept the lane green |

The working sentinel is `or media clean-audio`, which is spelled out literally in
the block. With that, replacing `lines.join("\n")` with `usage()` fails the lane:

```
["timeline", "insert-clip", "--help"] printed the whole usage block instead of its own verbs
```

The lesson is the same one `2aecb8a4` recorded: an assertion about absence has to
name something that is actually present somewhere. `!stdout.contains("some string
that never appears")` is a test that cannot fail, and three of them shipped in one
file before the mutant run caught them.

## What the three lanes hold

- `a_nested_verb_answers_help_with_its_own_line` — five verb paths across four
  groups each print their own line, and not the whole block.
- `help_for_a_verb_the_cli_does_not_have_is_refused` — `or timeline frobnicate
  --help` exits 2 and names the path.
- `help_for_a_group_lists_its_verbs` — `or export --help` lists formats, start,
  status and cancel.

## What this does not do

- **No `--help` for `or tools`.** That subcommand has its own dispatcher outside
  `commands::run`, and it is not a project verb; the mission's requirement is
  about the project/agent surface.
- **No argument-level help.** `--help` on a verb prints its usage line; it does
  not explain `--at` means "an exact NUM/DEN rational". That explanation lives in
  the prose below the usage block, and `or --help` is where it is read.

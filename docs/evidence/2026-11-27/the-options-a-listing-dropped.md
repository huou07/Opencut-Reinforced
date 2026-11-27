# The options a listing dropped

Last reviewed: 2026-11-27

## What was wrong

`or effects presets list --query TEXT` answered with the whole store:

```
$ or effects presets list --bogus-flag
No presets in /home/huou07/.or/presets.
$ or effects presets list --query
No presets in /home/huou07/.or/presets.
$ or effects presets list --id
No presets in /home/huou07/.or/presets.
```

Three different options, one answer, and no complaint about any of them. `or effects
transitions list` behaved the same way. Every other verb of the same noun refused a
flag it did not take:

```
$ or effects presets save --bogus-flag-probe
unknown option: --bogus-flag-probe
$ or effects transitions get --bogus-flag-probe
unknown option: --bogus-flag-probe
```

## Why it happened

The two `list` arms read the preset store and returned, never calling `Options::parse`.
The parser is what rejects an unknown option, so a verb that skips it accepts
everything — the flag is simply absent from `args`'s consumed indices and nobody
looks. That is not the same failure as a wrong refusal: a caller asking to filter a
listing and receiving every row has been told "there is only one row", which is a
claim about the data rather than an error about the request.

## The fix

Both `list` arms now parse their arguments with no flags declared:

```rust
"list" => {
    // A verb that reads a store accepts no options at all, and says so.
    Options::parse(&args[1..], &[], &[], json)?;
    let store = or_core::PresetStore::default();
```

No usage line changed: neither verb documented an option, so there was nothing to
remove. What changed is that the documentation is now enforced rather than merely
true.

## The lane, and why the two existing surveys could not see it

`crates/or_cli/tests/commands.rs::every_nested_reading_verb_refuses_an_option_it_does_not_take`
probes one unknown flag per sub-action of the four nested groups — `motion asset`
(6), `assets user` (5), `effects presets` (3), `effects transitions` (4) — through the
shipped binary, and requires `unknown option: --bogus-flag-probe`.

The round's earlier surveys compared a usage LINE against what a verb accepts, in
both directions, and would have required a flag to be documented before it could be
checked. A verb that parses nothing has no contradiction to find: it accepts what it
documents and, silently, everything else.

## Proven red

With the guard removed from the presets arm only:

```
thread 'every_nested_reading_verb_refuses_an_option_it_does_not_take' panicked:
  or effects presets list ignores an option it does not take
```

With both guards removed:

```
  or effects presets list ignores an option it does not take
  or effects transitions list ignores an option it does not take
test result: FAILED. 0 passed; 1 failed
```

## What this does NOT establish

That every verb which takes NO option refuses one — the lane names the four nested
groups, and the 44 top-level verbs were surveyed by hand in this round (43 of 44
refused; `or workspace session` answers `unknown workspace session action
--bogus-flag-probe`, which is a refusal about the ACTION rather than the option, and
is left as it is because the sub-action is what an agent guesses first). A verb added
after this round is not covered until it is added to the list.

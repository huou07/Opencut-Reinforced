# Transition presets: a named cut a project keeps

## The gap

`docs/reference/capability-matrix.md` row 133 said, of user-saved transition
presets:

> **MISSING** — … a transition preset would be a named kind+duration+curve, and
> nothing stores one yet.

Effect presets had a store, a CLI verb, a browser panel and a save dialog. A cut
had nothing: every transition had to be retyped, and the two numbers that decide
what it looks like — kind and length — could not be kept together.

## What shipped

`crates/or_core/src/transition_preset.rs`:

- `TransitionPreset { schema, name, version, kind, duration }`, wire kind as the
  engine's own `wire_name` (`whip_pan`, `film_burn`, …), length as an exact
  rational (`DurationFields { numerator, denominator }`).
- `to_reference()` refuses a kind this build cannot draw
  (`PresetError::Unreadable`) instead of falling back to a cross dissolve: a
  menu entry that becomes the wrong transition is worse than one that is absent.
- `duration_is_sane` compares exact rationals — at least one frame at 30 fps
  (`numerator * 30 >= denominator`), at most ten seconds
  (`numerator <= denominator * 10`) — so no float decides whether a file is
  legal.
- `TransitionPresetStore` at `preset_root()/transitions`, so a saved cut and a
  saved look cannot shadow each other's names. Saves go through
  `project_storage::atomic_replace_bytes`.
- Six lanes, and the name rule is the one `EffectPreset` already uses.

Surfaces:

- CLI `or effects transitions list|get|save|delete`, with `save --which in|out`
  reading the clip's real transition (never a field typed but not applied), and
  a refusal that names the missing side: `that clip carries no out transition
  to save`.
- Bridge `list_transition_presets`, `transition_preset_view`,
  `transition_preset_root`, `save_transition_preset`, `delete_transition_preset`
  and `transition_reference_for`, with `TransitionPresetView` carrying the kind's
  label and one summary line, because a chip reading "Whip third" does not say
  what it will do.
- The inspector's TRANSITIONS section now offers every saved transition above
  the built-in kinds, plus "Save in as…" and "Save out as…" with a name dialog.
  Applying a preset writes the kind AND the length it was saved at.

## Measured

Real project (`/tmp/px/p.orproj`), `OR_PRESET_ROOT=/tmp/tpres`:

```
or effects transitions save --name "Whip third" --json
  {"duration":{"denominator":3,"numerator":1},
   "file":"/tmp/tpres/transitions/whip-third.json",
   "kind":"whip_pan","name":"Whip third","slug":"whip-third"}
or effects transitions list          → 1
or effects transitions get --name "  whip THIRD "
                                     → kind whip_pan, duration 1/3
or effects transitions delete        → removed: true
or effects transitions delete        → removed: false
```

## A guard that could not fail, and the mutant that showed it

`validate()` originally repeated the kind check, so `to_reference`'s "unknown
kind is unreadable" branch was unreachable. A mutant that replaced an unknown
kind with `CrossDissolve` survived every lane. Deleting the duplicate — one
rule, in the place a caller actually calls — makes the same mutant fail:

```
an unappliable preset must not reach a menu
```

## What this is not

- No curve. A transition's shape is its kind; the easing a preset might carry is
  a separate contract that nothing stores yet.
- No synchronisation between project branches: editing a saved transition
  changes what a later *apply* does, never what an already-applied cut is.
- The picker applies to the incoming cut only; saving can name either side.
  Applying to the outgoing cut is a separate control rather than a mode, because
  a picker whose target depends on a remembered toggle applies the wrong thing
  silently.

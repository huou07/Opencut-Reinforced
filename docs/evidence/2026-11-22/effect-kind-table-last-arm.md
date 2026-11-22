# The table that stopped one kind short

## What happened

A clip's effects are written through one command, and that command has three
tables that must agree:

| table | what it answers |
|---|---|
| `effect_kind_code` (`crates/or_app_bridge/src/api/project.rs:2990`) | which number a kind is |
| `effect_from_view` (`:3045`) | what reference a number builds |
| `effect_kind_modified` (`:3013`) | **did the caller name this kind at all** |
| `LAST_EFFECT_KIND` (`:2979`) | the highest number the append loop walks |

`effects_from_view` uses the third table twice:

```rust
for effect in existing {
    let kind = effect_kind_code(*effect);
    if !effect_kind_modified(settings, kind) {
        effects.push(*effect);          // the caller said nothing: keep it
    } else if let Some(updated) = effect_from_view(settings, kind) {
        effects.push(updated);          // the caller stated it: replace it
    }
}
// …and then, for every kind the caller stated that the clip does not carry:
for kind in 1..=LAST_EFFECT_KIND {
    if effect_kind_modified(settings, kind) && let Some(effect) = effect_from_view(settings, kind) {
        effects.push(effect);           // append it
    }
}
```

`effect_kind_modified` is written as a match with a `_ => false` tail. Kind 20
(Pixelate) was added to `effect_kind_code`, to `effect_from_view`, to
`LAST_EFFECT_KIND`, to the bridge view, to the catalogue, to the CLI and to the
inspector — and **not** to `effect_kind_modified`, whose arms stopped at 19:

```rust
18 => settings.update_shadow_highlight,
19 => settings.update_clarity,
_ => false,          // 20 falls in here
```

So `update_pixelate: true` was read by nothing. Both arms of the loop then
behaved as if the caller had said nothing about pixelate:

- **On a clip with no pixelate yet:** the append loop skipped kind 20 and the
  clip's stack was unchanged. `Apply` answered success.
- **On a clip that already carried one:** the keep-arm held the OLD entry, so a
  person dragging the block size from 12 px to 24 px saw the wrapper answer
  `Updated timeline clip_id … at revision N` and the picture stayed at 12 px.

The CLI was not affected, which is why this survived: `set-clip-visual
--pixelate` writes through the CLI's own `upsert_effect` ladder and never goes
through `effects_from_view`. The whole defect lived on the path only the app
takes — the bridge command the inspector and the panel call.

## Why it survived a green suite

The lane that exists to catch exactly this gap is
`every_kind_the_writer_knows_is_appended_by_the_loop` (`project.rs:4763`). It
builds one reference per kind, maps them all through `effect_kind_code`, and
asserts the codes are contiguous from 1 and that the highest **is**
`LAST_EFFECT_KIND`. Its own comment records that it caught the same omission once
before, when kinds 18 and 19 were added and the table stopped at Grain.

It caught `effect_kind_code` falling behind. It could not catch
`effect_kind_modified` falling behind, because it never calls it: the lane proves
the numbering is complete, not that the walk **reads** every number. Three tables
agreeing is not something a count can check.

## The fix

One line, in the table that was short:

```rust
20 => settings.update_pixelate,
```

## Proven red

Four lanes, written before the fix and each failing on the shipped code.

| Lane | Where | Red |
|---|---|---|
| `a_caller_that_names_one_effect_ends_with_that_effect_on_the_clip` | `crates/or_app_bridge/src/api/project_clip_settings.rs::visual_write_tests` | `Pixelate { size_milli: 24000 } was named on an empty clip and the clip ended with []` |
| `a_caller_that_changes_one_effect_replaces_only_that_entry` | same module | `Pixelate { size_milli: 24000 } replaced its entry and kept the neighbour` — the neighbour clause is the point: a lane with a single-entry stack would look the same either way |
| `every_kind_the_writer_knows_is_appended_when_a_caller_names_it` | `crates/or_app_bridge/src/api/project.rs::effect_kind_table_tests` | `kind 20 was named and the append loop produced []` |
| `a pixelate applied to a clip that has none` | `apps/or_app/integration_test/core_bridge_test.dart` | the same value never reaching the clip through the real host |

The first two go through `apply_visual_settings`, which is the function the
bridge command body runs, so they fail the way a person meets the defect rather
than as a table assertion. The third loops `1..=LAST_EFFECT_KIND` rather than
listing kinds, so the next kind added is covered without anyone remembering the
lane exists. The fourth is the journey: it applies a block size through the same
gateway call the inspector sends, reads it back, and then saves and reopens to
show the entry is in the file rather than only in memory.

## Measured

- `cargo test -p or_app_bridge --lib` → **215 passed / 0 failed / 13 ignored**
  (212 before: three new lanes).
- Restoring the shipped table (`_ => false` with no kind-20 arm) →
  `test result: FAILED. 212 passed; 3 failed`, the three names above.
- `cargo test -p or_core --lib` → 683; `cargo test -p or_cli` → 5 + 34 + 5 + 62.
- `flutter analyze --no-pub` clean; `flutter test` → **881 passed**.
- A real project through the CLI confirms the surface that always worked:
  `or timeline set-clip-visual --pixelate 24000` →
  `[{"kind": "pixelate", "value": {"size_milli": 24000}}]`, and
  `--pixelate 1000` clears it, because the CLI does not use this table.

## What this is not

- **Not a rendering fix.** The block loop, the averaging rule and the alpha
  handling were correct; the effect never reached the stack to be drawn.
- **Not a claim that the tables now cannot drift.** Three tables, a constant and
  a hand-written lane are still five things. The lane added here makes the
  *reader* checked, which is the gap that was open; a generated table would
  close the rest, and is not this increment.
- **Not a fix for the reverse direction.** A kind added to
  `effect_kind_modified` but not to `effect_from_view` would make the loop
  append nothing for a stated kind — `effect_from_view` returning `None` is
  silently filtered by the `let Some(..)` arm. That shape is not exercised by
  any lane here.

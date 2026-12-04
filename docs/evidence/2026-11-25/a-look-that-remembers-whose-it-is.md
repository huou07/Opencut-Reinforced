# A look that remembers whose it is

Last reviewed: 2026-11-25
Revision audited: `03c5253d`

The capability matrix row `Asset provenance + licence metadata` named one gap in
its last cell:

> not enforced for SAVED PRESETS: an effect or transition preset carries no
> licence, author or origin, so a preset made from a licensed LUT says nothing
> about the LUT

That is not a missing convenience. A look is where a licence most often comes
due: a person buys a LUT, builds a look on top of it, saves the look, and uses it
in a video delivered to a client. The obligation attaches to the LOOK, and the
file recorded nothing but numbers.

## Why the obvious shape was wrong

The first draft put a licence object on the preset with `#[derive(Default)]` and
a `UserAssetLicence::default()` inside it. That compiles, round-trips, and is
wrong: `UserAssetLicence::default()` names itself "All rights reserved", which is
a claim. Every look a person made from their own grade would then say somebody
had reserved rights to it, and a shipping check reading the file would believe
it.

The default had to be `String::new()` — a licence with a blank name — and the
serialisation had to omit the whole object for it:

```rust
#[serde(default, skip_serializing_if = "PresetProvenance::is_blank")]
pub provenance: PresetProvenance,
```

which has a second benefit worth stating: a preset saved by this build still
parses in a build that predates the field, because an unknown key is refused by
`deny_unknown_fields` and a blank provenance writes no key at all.

## One vocabulary, three callers

The four facts a shipping decision needs were already spelled out for the asset
library. Rather than a second table in the bridge, the table moved into
`crates/or_core/src/user_asset.rs` as `UserAssetLicence::from_name`, and the
preset store, the asset library and the CLI all call it. The bridge's first
version had its own copy — the sabotage that followed is why it does not any
more.

```text
crates/or_core/src/user_asset.rs::UserAssetLicence::from_name
  ← crates/or_app_bridge/src/api/effect_library.rs::save_effect_preset
  ← crates/or_cli/src/commands.rs::run_effects_presets
```

Two properties are asserted rather than assumed:

- An unrecognised name closes every permission. `Studio Licence v3` is recorded
  as written and allows nothing. A licence this build cannot interpret must not
  be assumed permissive; that is the expensive direction of the mistake.
- A blank name is empty, not the default. `""` means "nobody stated one".

## The line, and the absence of one

`attribution_line()` returns `Option<String>`. `None` when the licence asks for
no credit; `Some(…)` naming the source, the author and the licence when it does.
The case that matters is the one the type cannot express: a licence that DEMANDS
a credit and a preset that records no author. Returning `Some("(CC BY 4.0)")`
would let a credits page print a line with nobody after it and believe the
obligation discharged. The honest answer is `Some("a saved preset (CC BY 4.0)")`
— still naming the licence, because an empty string reads as no licence at all.

The same reasoning put the sentence in the verb: a save that owes a credit
answers

```text
Saved Teal Orange to …/teal-orange.json
Credit owed: Teal Orange LUT by Sam Rivera (CC BY 4.0)
```

and a look nobody licensed answers only the first line. Printing "credit owed"
for a look that owes none is its own wrong answer, so the unlicensed half of the
lane asserts the ABSENCE.

## The same obligation on a cut

A transition pulled from a template pack carries a licence exactly as a bought LUT
does, so the round was not finished while `TransitionPreset` recorded none. The
shape is deliberately the effect preset's own — the same `PresetProvenance`, the
same `is_blank` predicate, the same `skip_serializing_if` — because two preset
stores with two provenance shapes would be two places a licence has to be taught,
and the second one always drifts.

One design decision differs. `from_reference` keeps three arguments and a
`with_provenance` chain sets the terms, because almost every caller is capturing
from a clip and knows nothing about licences: a fourth positional argument would
put a `PresetProvenance::default()` at twenty call sites, which reads as "nobody
licensed this" rather than as "not asked yet". The chained form says which callers
know.

## What travels where

| surface | how the terms arrive |
|---|---|
| engine | `PresetProvenance { licence, author, origin, source }`, `MAX_FIELD_CHARS = 200`, omitted when blank |
| vocabulary | `UserAssetLicence::from_name`, one table for CC0/CC BY/CC BY-SA/CC BY-ND/CC BY-NC/CC BY-NC-SA/CC BY-NC-ND/MIT/Apache-2.0/BSD-3/GPL-3 |
| bridge | `PresetTermsInput` — a struct, because clippy refused eight arguments and the fix is a struct, never `#[allow]` |
| CLI | `--licence --author --origin --source` on `or effects presets save`, carried into `list` and `save` JSON |
| window | the save dialog behind **Where did it come from?**, `ProjectPresetLicence`, `copyright_outlined` on a credited chip |
| window, a cut | the same folded control on the transition dialog, `saveTransitionPreset(…, licence:)`, the same glyph on a `transition-saved-*` chip |

## Proven red

| sabotage | result |
|---|---|
| an unknown licence assumed permissive (`_ => (false, true, true, false)`) | `assertion failed: !unknown.allows_commercial_use` — twice, once in the bridge copy and once after the table moved to `or_core` |
| a blank licence defaulted (`return Self::default()`) | `left: "All rights reserved" / right: ""` |
| `from_visual` filling the default licence | `a look the person made carries no empty licence object: {…"provenance":{"licence":{"name":"All rights reserved"…}}}` |
| the credit line collapsed to the licence name | `left: Some("a saved preset (CC BY 4.0)") / right: Some("Teal Orange LUT by Sam Rivera (CC BY 4.0)")` |
| the omission key dropped from `provenance` | the same "carries no empty licence object" failure, with `"name":""` |
| provenance validation disabled | `left: Ok(()) / right: Err(InvalidProvenance)` |
| the view's `attribution` taken from `licence.name` | `left: "CC BY 4.0" / right: "Teal Orange LUT by Sam Rivera (CC BY 4.0)"` |
| the CLI flags parsed and then dropped | `left: String("") / right: "CC BY 4.0"` |
| the CLI sentence always bare | "the verb must name the credit it owes: Saved Teal Orange 2 to …" |
| the dialog collecting the terms and passing `const ProjectPresetLicence()` | `Expected: 'CC BY 4.0' / Actual: ''` |
| the chip marker removed | `Found 0 widgets with icon "IconData(U+0EF87)"`, "a credited look must be marked in the list" |
| the chip tooltip reverted to the summary | `Expected: contains 'Teal Orange LUT by Sam Rivera (CC BY 4.0)' / Actual: 'Bought Teal — exposure'` |
| the cut's chain setter dropping what it was given | `left: "" / right: "CC BY 4.0"` |
| the cut's omission key dropped | `a cut nobody licensed writes no provenance key: {…"provenance":{"licence":{"name":""…}}…}` |
| the cut's provenance validation disabled | `left: Ok(()) / right: Err(InvalidProvenance)` |
| the transition view's `needs_credit` forced false | `assertion failed: view.needs_credit` |
| the transition view's licence blanked | `left: "" / right: "CC BY 4.0"` |
| the cut's CLI flags parsed and dropped | `left: String("") / right: "CC BY 4.0"` |
| the cut's CLI sentence always bare | `the verb must name the credit it owes: Saved Bought whip 2 to … (in cut)` |
| the transition dialog passing a constant | `Expected: 'CC BY 4.0' / Actual: ''` |
| the transition chip marker removed | `Found 0 widgets with icon "IconData(U+0EF87)"` |

The first row is the one that changed the code rather than a test. The bridge had
its own copy of the licence table; the sabotage in the copy failed its own lane
and left the core one silent, which is exactly what two tables look like from the
outside. The table moved, the lanes moved with it, and there is now one place a
licence name is interpreted.

## Two things clippy decided

`save_effect_preset` reached eight arguments and clippy refused it:

```text
error: this function has too many arguments (8/7)
```

The fix was `PresetTermsInput`, not an `#[allow]` — the same rule the user-asset
round already paid for with `UserAssetFacts`. And the binding regeneration turned
the four strings into one generated class, which the Dart barrel had to learn to
export; `flutter analyze` names the missing symbol rather than the barrel, so the
error reads `The function 'PresetTermsInput' isn't defined`.

## Verification

- `cargo test -p or_core --offline --lib effect_preset` → **17 passed**, `transition_preset` → **12 passed**.
- `cargo test -p or_core --offline --lib user_asset` → **14 passed**.
- `LD_LIBRARY_PATH=… cargo test -p or_app_bridge --offline --lib preset_tests` → **6 passed**.
- `LD_LIBRARY_PATH=… cargo test -p or_cli --offline --test semantic_cli a_saved_look_records` and `a_saved_cut_records` → **1 passed each**.
- `flutter test --no-pub` → **972 passed, 6 skipped**.
- Workspace: **1850 passed, 0 failed, 40 ignored**.
- `cargo clippy --workspace --all-targets --offline -- -D warnings` → clean.
- `cargo fmt --all -- --check` → `FMT_OK`.
- `flutter analyze --no-pub` → "No issues found!".

## What is not claimed

Nothing REFUSES a save that states no terms — the record is asked for, not
enforced, because most looks and most cuts are the person's own and a refusal
would make the ordinary case an obstacle. The licence table recognises the names
this project's catalogue ships under and treats everything else as closed; it
does not read a licence DEED, and it does not check that a typed name is real. An
ORIGIN is recorded and listed but never fetched: a URL in a preset is a note to a
person, not a claim the build verified.

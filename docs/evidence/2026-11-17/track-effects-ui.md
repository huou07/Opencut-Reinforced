# Grading a track from its own menu

Date: 2026-11-17
Revision: `deb7692d`
Closes: the "no panel UI" limit recorded in `docs/evidence/2026-11-17/track-effects.md`.

## Why this round existed

The previous round shipped track-level effect stacks reachable **only from the
command line**. The mission names that shape explicitly: "interactions must be
visual, undoable and not require CLI for basic UI features". A capability a person
cannot reach is not a capability the product has.

## The menu, not a sixth icon

The first attempt added an icon button to the track header. The existing lane
`a bounded track count stays readable inside the fixed lane` failed immediately —
the same measurement that put the mute in this menu, and for the same reason: the
header has five controls at 272 px, and a 101-clip count begins to ellipsize as
soon as a sixth appears.

So the control went into the track's existing `Move track` menu:

```
Move up
Move down
───
Mute sound            (video tracks)
───
Track effects (2)…    (video, text and caption tracks)
```

The label states the count, so a grade is discoverable without opening the dialog,
and the menu's `enabled` gained `|| track.state.effects.isNotEmpty()` — a track
that already carries a grade must stay reachable even when it cannot be moved.

## One authoritative constructor

`EffectReference::from_wire_values(id, amount_milli, radius_milli, levels)` is the
inverse of `wire_name` plus the bridge's value extraction, and it lives in
`or_core` rather than in each caller:

> two callers that each wrote their own table would be free to disagree about which
> value slot belongs to which field — and the disagreement would show up as a wrong
> picture rather than a compile error.

Lane `every_effect_round_trips_through_its_wire_values` walks all twelve variants.
**Proven red** by deleting the posterize arm: `assertion left == right failed:
posterize`. It also pins that an unknown name builds nothing rather than something
arbitrary.

## FRB cannot carry the domain enum

A first attempt put `Vec<or_core::EffectReference>` on `ProjectTimelineTrackStateView`.
The generator turned it into `RustAutoOpaqueInner<EffectReference>` and the crate
did not compile (`cannot find type EffectReference` in `frb_generated.rs`). The
field was reverted and the stack travels as `EffectPresetEntryView` — the same
shape a saved look already uses, so a track stack and a preset are one
representation in Dart instead of two that can drift.

Three lanes pin the trip:

- `a_stack_survives_the_trip_through_the_entry_shape` — four effects with a bypass
  bit in the middle come back **identical**, values, order and bypass included;
- `a_bypass_bit_names_the_entry_at_its_own_index` — a reordered view would bypass
  the wrong effect;
- `an_unknown_entry_builds_nothing` — including a known name with a missing
  required value.

`TrackStateView` lost `Copy` (it holds a `Vec`) and gained `Clone, PartialEq`;
`EffectPresetEntryView` gained `PartialEq` so the view can derive it.

## A write must not erase what it does not mention

`set_timeline_track_state` now reads the track before writing:

```rust
let current = self.track_state_now(project_id_parsed, instance_parsed, track_id)...;
let mut effects = current.effects().to_vec();
let mut bypassed = current.bypassed();
if state.update_effects { /* rebuild, refusing an unbuildable entry */ }
```

The rule is the same one the CLI follows: a command that writes one field must
start from the state the project holds. The mix dialog moves a fader and leaves the
grade alone; the effects dialog restates the stack and has every entry built or the
write refused with `INVALID_EFFECT` — a stack that silently loses a member is a
wrong picture with no message.

`track_state_now` returns `ProjectBridgeError` rather than `ProjectActionResult`
because clippy objected to the 168-byte `Err` variant, and the caller wraps it once.

## The journey caught my own mistake

`scripts/ui_scenarios/track-effects.json` (27 steps): new project → import → insert
→ open the track menu → `Track effects…` → pick `brightness` → Apply → ⌘S →
read the saved project.

The first version asserted `…effects.0.id == "brightness"` and failed with
`expected … to be brightness but it is null` — while the **file was correct**. The
stored shape is the effect's own struct:

```json
"effects": [{ "kind": "brightness", "value": { "amount_milli": 100 } }]
```

The assertions now name `effects.0.kind` and `effects.0.value.amount_milli`. A
journey that reads the file is only as good as the paths it names, and the failure
message distinguished "the app did nothing" from "I looked in the wrong place"
only because it reported the actual value.

**PASS 27/27 on macOS**, and **proven red** by removing the `with_effects` call:
`step 25 (expect_file_json) wrong_value: None - expected
project.timeline.tracks.0.state.effects.0.kind to be brightness but it is null`.

## Gates

| Gate | Result |
|---|---|
| `cargo test --workspace` (macOS) | **1 232 passed / 0 failed / 35 ignored** |
| `or_app_bridge --lib` | **123 passed / 12 ignored** |
| `flutter test` — macOS **679 / 0**, Debian **674 / 5 skipped**, Windows **670 / 9 skipped** (`RESULT exit=0`) |
| `flutter analyze` | clean |
| `cargo fmt --all -- --check` | clean |
| `clippy -D warnings` | 0 errors |
| `check-repo.sh` | PASS (1 273 files) |
| Journey `track-effects` | **PASS 27/27** macOS; red-proof recorded |

## Limits

- No screen recording or screenshot review of the dialog beyond the journey's own
  `shot` steps; the visual layout of the effects list inside a dialog was not
  assessed by eye.
- Only macOS ran the journey. Debian and Windows ran the Flutter lane
  (**674 / 5 skipped** and **670 / 9 skipped**), which compiles and exercises the
  new dialog widget; the interactive journey itself has not been run there. That is
  a real gap in evidence, not a claim of parity: a dialog can render correctly in a
  widget test and sit under the fold in a real window.
- `--brightness` style CLI flags cover four of the twelve effects; the dialog
  reaches all twelve through the catalogue, so the gap is now CLI-only rather than
  product-wide.

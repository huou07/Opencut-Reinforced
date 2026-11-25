# A preset remembers which cut it came from

*2026-11-25. The capability matrix row `Transition presets saved by a user` ended
with an admission in its own text: "applying a preset targets the incoming cut
only — naming the outgoing side is a save, not an apply". That sentence described
a defect, not a design. This page records the defect, the fix, and the two things
the fix had to keep working.*

## The defect, exactly

A clip has two joins. "Save in as…" and "Save out as…" read the right one from the
clip — `save_transition_preset` in
`crates/or_app_bridge/src/api/effect_library.rs` matched on `outgoing` to choose
`visual.transition_out` or `visual.transition_in` — and then called

```rust
or_core::TransitionPreset::from_reference(&name, reference)
```

which had no side parameter, because `TransitionPreset` had no side field. The
fact was used to pick the reference and then discarded. On the way back,
`_applySavedTransition` in `apps/or_app/lib/screens/editor_inspector_panel.dart`
wrote `transition_in_kind`, `transition_in_duration` and `_transitionInEasing` for
every preset, whatever edge it was captured from.

So: a person saved "a whip pan out" and got a whip pan in. The `--which out` flag
the CLI already offered made a file whose content did not depend on it at all.

## The fix, and why the side is an argument

`TransitionPreset` gained

```rust
#[serde(default, skip_serializing_if = "side_is_entering")]
pub side: TransitionSide,
```

and `from_reference(name: &str, side: TransitionSide, reference: TransitionReference)`
takes the side as an ARGUMENT rather than assuming the incoming one — assuming it
is precisely how the outgoing cut came to be saved and then applied to the wrong
edge, and a default argument would let that happen again silently.

`TransitionSide` has two variants and two wire words:

```rust
#[serde(rename = "in")]  Entering,
#[serde(rename = "out")] Leaving,
```

**The explicit renames are load-bearing.** The first version used
`#[serde(rename_all = "snake_case")]`, which writes `entering` / `leaving` into
the file while the CLI's `--which` answers `in` / `out` and the settings fields
are `transition_in` / `transition_out` — two vocabularies for one fact. A lane
caught it immediately:

```
assertion `left == right` failed: an outgoing preset writes the side it belongs to
  left: Some("leaving")
 right: Some("out")
```

## The old files, and why they read as incoming

A preset file written before this change has no `side` key. It reads as the
INCOMING cut. That is not a guess about what the author meant: the incoming cut is
what every build before this one wrote when applying a preset, so the reading
keeps the behaviour those files were saved under. A missing field reading as
`Leaving` would silently move every old preset to the other edge.

The other direction is kept too. An incoming preset serialises with NO `side` key,
so a file this build writes stays readable by the build before it; an outgoing one
writes `"side": "out"`, and an older build drops it rather than misapplying it,
because `TransitionPreset` carries `#[serde(deny_unknown_fields)]`.

## What travels where

| Surface | What changed |
|---|---|
| `crates/or_core/src/transition_preset.rs` | `TransitionSide` (`wire_name`, `label`, `parse`, `from_outgoing`), the `side` field, `from_reference` taking it |
| `crates/or_app_bridge/src/api/effect_library.rs` | `save_transition_preset` STORES the side; `TransitionPresetView` gained `side` and `side_label`; the summary line ends `incoming` / `outgoing` |
| `crates/or_cli/src/commands.rs` | `save` passes `TransitionSide::from_outgoing(which == "out")`; `save` / `list` / `get` all emit `"side"` and name it in the human line |
| Dart model | `ProjectTransitionPreset.side` (`ProjectTransitionSide.incoming/outgoing`, `fromWireName` defaulting to incoming) |
| `editor_inspector_panel.dart` | `_applySavedTransition` writes `${side}_kind` / `${side}_duration` and the matching easing flag; each chip shows its edge |

## Proof that the lanes discriminate

| Sabotage | What the lane said |
|---|---|
| CLI `save` always stores `TransitionSide::Entering` | `the cut it was captured from is stored, not just used to read the clip` — `left: String("in") / right: "out"` |
| The inspector applies every preset to the incoming cut (`final outgoing = false;`) | `Expected: ProjectTimelineTransition.fadeThroughBlack / Actual: ProjectTimelineTransition.none` |

Both restored and re-run green afterwards.

## Verification

- `cargo test -p or_core --offline --lib transition_preset` → 9 passed.
- `LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib" cargo test -p or_app_bridge --offline --lib transition` → 12 passed.
- `LD_LIBRARY_PATH=… cargo test -p or_cli --offline --test semantic_cli transition_preset` → 1 passed (both edges, through the saved files).
- `flutter test --no-pub test/widget_test.dart --plain-name "a preset saved from the outgoing cut lands on the outgoing cut"` → 1 passed.
- `flutter analyze --no-pub` → "No issues found!".

## What is not claimed

A preset that holds BOTH edges. One chip applies one cut; a two-sided preset would
need a control that writes both, and there is none. The row's own "What this is
not" now says this instead of the asymmetry it used to admit.

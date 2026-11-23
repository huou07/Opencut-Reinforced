# The transition names were spelled in three places

*2026-11-23. After the effect kinds were consolidated into one table, the same shape
was still sitting one enum over: `ProjectTimelineTransition` had a hand-written
`wireName` switch, a hand-written `label` switch, and the inspector had a THIRD switch
mapping a catalogue id back to a kind — with `orElse` returning "no transition".*

## Three copies, and what each could lose

| where | what it held | how it failed |
|---|---|---|
| `ProjectTimelineTransition.wireName` (`apps/or_app/lib/project/project_gateway.dart`) | the engine's 14 wire names | a new kind added to the engine and to this switch's neighbour but not here writes the wrong name into a saved project |
| `ProjectTimelineTransition.label` (same file) | the words a control draws | a kind without a row draws whatever the fallback says |
| `_transitionWireName` / `_transitionCatalogId` (`apps/or_app/lib/screens/editor_inspector_panel.dart`) | the same 14 names again, plus `_transition` | `_applyCatalogEntry` resolved a pick with `firstWhere(…, orElse: () => ProjectTimelineTransition.none)`, so a catalogue id this build did not know **applied "no transition"** and reported success — the AC28 substitution defect, one enum over |

`none` is the reason the third copy was slightly different: the engine has no
`none` kind at all — absence of a `TransitionReference` is how "no transition" is
stored — so the Dart enum's first value is a UI state, not a wire value. Two tables
that must agree about 14 names and disagree about a 15th is how the copies drifted.

## The consolidation

One table, defined beside the enum it describes, because the enum's own index is the
code the bridge numbers:

```dart
const List<(ProjectTimelineTransition, String, String)> _transitions = [
  (ProjectTimelineTransition.crossDissolve, 'cross_dissolve', 'Cross dissolve'),
  …
  (ProjectTimelineTransition.morph, 'morph', 'Morph'),
];
```

with `transitionTableOrder` (the wires in table order), `transitionCatalogIds`,
`transitionForCatalogId`, `transitionCatalogId`, `transitionWireName`,
`transitionLabel`. `wireName` and `label` on the extension now delegate; the
inspector's switch is gone and its pick refuses in words:

```
The library names a transition this build does not carry ("…"), so nothing was changed.
```

`none` is excluded from the table and its catalogue id is null — a fact the lane
asserts rather than skips.

## The lane had to compare ORDER, not membership

The first version compared a per-enum lookup against the engine's arms:

```dart
final app = [for (t in ProjectTimelineTransition.values) if (t != none) transitionWireName(t)];
expect(app, engine);
```

That compares `engine` order against `ENUM DECLARATION` order, so **a mutant that
swapped two rows of the table survived it** — the lookups still answered correctly
because a lookup by identity does not care where the row sits. Since the bridge
numbers the kinds by that sequence (`transition_from_view` maps 1..=14), an out-of-order
table writes the neighbouring join. `transitionTableOrder` exists for that reason, and
the lane now compares the table's own list:

- deleting the `glitch` row → `Expected: [...] Actual: [...]` plus `Expected: not null`
- **swapping `glitch` and `whip_pan`** → the order lane fails with "the table is
  complete AND in the engine order"

A second vacuity the first attempt had: the transition lanes were declared in a
`mainTransitions()` function that `main()` never called, so `flutter test` reported
four passing effect lanes and ran nothing else. They are now invoked from `main`, and
the file says why.

## Measured

- `flutter analyze --no-pub` → `No issues found!`
- `flutter test` in `apps/or_app` → **911 passed, EXIT=0** (907 before: four transition
  lanes, plus the ordering assertions)
- `scripts/or_ui.py run scripts/ui_scenarios/transition-gui.json` → `RESULT: OR_UI=PASS`
  (puts a cross dissolve on a clip from the inspector's preset row, applies it, reads
  the field back)
- `OR_SKIP_ANDROID=1 ./scripts/check-repo.sh` → PASS (1459 files)

## What this is not

- Not a change to the engine's transition set: the fourteen kinds, their arrival
  declarations and their renderer are untouched.
- Not a merge of the effect and transition tables. They are two enums with two
  numbering schemes and the app needs both; what they now share is the discipline —
  one hand-written list per enum, in the engine's order, guarded by a lane that reads
  the engine's source.
- Not the last copy in the app. `_transitionPresetKey` still spells three special
  cases (`none`, `cross`, `black`) because a control's widget key is not a stored
  value; its doc comment now says so, having previously claimed to be derived from the
  wire names when it was not.

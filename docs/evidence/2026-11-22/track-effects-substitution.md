# A pick that could draw a different effect, or nothing and say nothing

The track effects dialog applies a catalogue entry by re-reading the catalogue at
the moment of the pick, because the amount it writes is the catalogue's own
default rather than a number the app duplicates. Two reads of the same list is a
race, and the code answered it badly in two ways.

## What happened

`apps/or_app/lib/screens/editor_timeline_dialogs.dart` resolved the entry with

```dart
final entries = await (loadEntries ?? rust.listEffects)(
  query: '',
  category: null,
);
final entry = entries.firstWhere(
  (candidate) => candidate.id == id,
  orElse: () => entries.first,
);
```

Two defects, one line apart:

1. **Substitution.** If the catalogue no longer carries the picked id — a build
   that dropped an effect, a filtered read, a stale panel — the dialog applied
   the FIRST row instead. The track then carried an effect nobody chose, the
   summary named it, and nothing said why. On a track that reaches every clip
   below it, that is a grade applied to a whole edit by accident.
2. **A silent nothing on failure, and a crash on an empty list.** The read was
   unguarded, so a bridge error surfaced as an unhandled exception inside an
   `onTap`; and when the read answered an empty list, `entries.first` threw
   `Bad state: No element`.

The clip inspector never had this shape: `_catalogEntry(id)` returns null and
`_applyCatalogEntry` returns early. The dialog was the one surface that
substituted.

## The fix

The pick now FINDS the entry, and there are two sentences for the two ways a pick
can fail — both drawn inside the dialog, because a refusal nobody can see is a
pick that did nothing:

* `The effect library could not be read, so nothing was added: <error>` — the
  read threw.
* `The library no longer carries "<id>", so nothing was added. Refresh the list
  and pick again.` — the read answered without the id.

The notice sits under the stack summary with key
`timeline-track-effects-notice`, and it clears on the next pick that works.

Adding that line exposed a second, older defect: the dialog's content was a
fixed `Column` inside a `SizedBox(width: 460)`. With twelve effects on the track
plus the whole effect library plus one more line, the column was **544 px taller
than an 800×600 window** (51 px with a short stack) and Flutter painted the
striped overflow bar instead of the sentence that explains the refusal. The
content is now a `SingleChildScrollView`, which is what an `AlertDialog` with a
library inside it needed anyway.

## Proven red

| Lane | Mutant restored | Result |
|---|---|---|
| `a pick the catalogue no longer carries is refused, not substituted` | `orElse: () => entries.first` behind an `entries.isNotEmpty` guard | `Expected: exactly one matching candidate / Actual: Found 0 widgets with key [<'timeline-track-effects-notice'>]`, and with the assertion order that reads the written value first: `Expected: empty / Actual: [Instance of 'ProjectTrackEffect']` — the substitution, named |
| `a library that cannot be read says so and adds nothing` | the unguarded `await (loadEntries ?? rust.listEffects)(…)` | `Found 0 widgets with key [<'timeline-track-effects-notice'>]` |
| `a twelve-effect stack and a notice still fit the window` | the `SingleChildScrollView` removed, back to the fixed `Column` | `A RenderFlex overflowed by 544 pixels on the bottom.` |

The third lane is why the scroll view is part of this change rather than a
cosmetic afterthought: the notice is the fix, and without the scroll view the
notice is invisible on a full stack.

## Measured

* `flutter analyze --no-pub` → `No issues found! (ran in 2.0s)`.
* `flutter test` in `apps/or_app` → `00:43 +862: All tests passed!` (859 before
  this increment; the four new lanes and one net change).
* Debian and Windows run the Rust workspace, which this increment does not
  touch; the last three-host numbers stand in
  [docs/reference/testing.md](../../reference/testing.md).

## What this is not

The dialog still re-reads the whole catalogue on every pick. Passing the entry
down from the panel would remove the race entirely — the panel already has the
entry in hand when the tile is tapped — but `EffectBrowserPanel.onApply` is
`Future<void> Function(String id)` and changing that signature touches the clip
inspector, the track dialog and two widget lanes. The refusal is the correct
behaviour either way; removing the second read is a refactor with its own
increment.

There is also no retry control: a refusal says "refresh the list and pick again"
and the browser's own search field is the refresh. A button that re-reads one
entry would be better and is not claimed here.

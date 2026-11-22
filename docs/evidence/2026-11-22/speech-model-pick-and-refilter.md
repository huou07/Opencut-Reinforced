# The row that was replaced while nobody was looking

## What the two dialogs did

`_chooseSpeechModel` in `apps/or_app/lib/shell/app_shell.dart` reads the local
speech-model catalogue once when it opens and then **re-reads it twice more**:
after a download finishes and after an installed model is removed. Both re-reads
resolved the row to select with the same expression the INITIAL pick used:

```dart
choice = catalog.firstWhere(
  (candidate) => candidate.modelId == downloaded.modelId,
  orElse: () => catalog.first,   // 1 437
);
choice = catalog.firstWhere(
  (candidate) => candidate.active,
  orElse: () => catalog.first,   // 4 505
);
```

Two different questions were being answered by one rule:

| question | honest answer |
|---|---|
| "What row should the dialog draw before anyone chooses?" | the active row, or the first row if none is marked — a dialog has to select something |
| "Which row did the person just act on?" | **that** row, or none. If the answer dropped it, the dialog must say so |

After a download, `orElse: () => catalog.first` selected a model the person did
not download while the button underneath read "Use model" — a promise about which
model would run the captions, and one the person had no reason to doubt. After a
removal, it could select an unrelated model in the same way.

The failure needs the catalogue answer to **drop the row**, so it is not
reproducible by reading the code alone: the ordinary path returns the row. That
is what makes it the kind of defect a green suite misses — the lane has to make a
re-read answer something different from the first read.

## The fix: the rule is spelled once, and the two questions get two answers

`apps/or_app/lib/production/speech_model_choice.dart` (new) holds both:

```dart
ProjectTranscriptionModel? speechModelById(List<ProjectTranscriptionModel> catalog, String modelId);
ProjectTranscriptionModel? activeSpeechModel(List<ProjectTranscriptionModel> catalog);
```

`speechModelById` returns **null** rather than a substitute. The dialog's `adopt`
helper then keeps the rule in one place:

```dart
void adopt(List<ProjectTranscriptionModel> refreshed, {
  required String? wantedId, required String wantedLabel, required String what,
}) {
  catalog = refreshed;
  final wanted = wantedId == null ? null : byId(wantedId);
  final fallback = activeOne();
  if (wanted != null) { choice = wanted; errorText = ''; return; }
  if (fallback == null) { errorText = 'No speech model is left …'; return; }
  choice = fallback;
  errorText = 'The catalogue this build reports does not carry $wantedLabel after '
      '$what, so "…" is selected. Check it before using it.';
}
```

The selected row still moves — a dialog cannot select nothing — but the moving is
**reported**, in the dialog's own error line (`speech-model-error`), naming the row
that vanished and the row that took its place. Silence was the defect; a sentence
is the fix.

## Proven red

| Mutant | Result |
|---|---|
| `speechModelById` falls back to `catalog.first` (the shipped shape) | `apps/or_app/test/speech_model_choice_test.dart::a model an answer dropped is not replaced by a neighbour` → `Expected: null` |
| `adopt` selects the fallback with `errorText = ''` | `apps/or_app/test/widget_test.dart::removing the selected model says so instead of selecting a neighbour` → `Found 0 widgets with key [<'speech-model-error'>]` |

The second lane is a real journey through the dialog: it opens the audio tools,
opens the picker, removes the installed model, and the fake catalogue's second
answer has forgotten it. `_FakeProjectGateway.transcriptionCatalog` exists so a
lane can make a re-read drop a row at all.

## What this is not

- **Not a fix for the initial pick.** The first read still falls back to the first
  row; a dialog has to have a selection, and the person is looking at the list.
- **Not a re-read of the whole catalogue on every action.** Only the two actions
  that already re-read it are covered.
- **Not a claim about the runtime.** Whether the selected model can actually run
  is `providerAvailable`, a separate sentence the dialog already draws.

## Measured

`flutter analyze --no-pub` clean; `flutter test` → **881 passed** (876 before this
increment and the relink lanes).

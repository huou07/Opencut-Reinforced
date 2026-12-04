# A refusal the row could not say

Date: 2026-11-27
Owner request: finish every remaining feature and optimise the product.

## The limitation

The render panel draws one row per composition link. A stale row offers a render
button, and pressing it calls the engine. Three things can come back: a file was
written, the engine declined because there was nothing to do, or the render
failed.

The row showed none of them. `_CompositionRowState._render` awaited the answer
and discarded it, and caught every exception with a comment that explained why
that was fine:

```dart
    try {
      await render();
    } catch (_) {
      // A render that failed is not this panel's to report: the engine's own message is
      // where the reason lives, and the row stays stale, which is the honest state.
    }
```

The comment names two things that were not true. "The engine's own message is
where the reason lives" — the message was in the thrown exception, and this was
the only place holding it. `_renderComposition` in
`apps/or_app/lib/screens/editor_shell_preview_screen.dart` is called by this
panel alone, so the panel was the only surface that could have shown it. And "the
row stays stale, which is the honest state" — the state is not a report about the
press. It is the ledger's answer about the file on disk, and it was stale before
the press as well.

So the outside of a failed render was: the spinner stops, the button comes back,
and the row says exactly what it said a moment earlier. That is also what a
button whose handler was never wired up looks like. The refusal label the engine
*does* return for a declined render — `ProjectCompositionRefresh.label`, already
written and already carried through the bridge — was discarded the same way.

## Why this was not visible in a lane

`apps/or_app/test/composition_panel_test.dart` had a lane named "a render that
failed leaves the row saying what it said". It asserted the row still said
`Stale`, that no exception escaped, and that the spinner was gone. Every one of
those held. The lane encoded the sentence "a failed render is not a state change"
as though it were the whole contract, when the contract is the state *and* what
happened.

This is the same shape as the export-refusal round: a lane built from the model
the code already had cannot see what the model leaves out.

## The second half: eleven codes that reached nobody

The panel's exception path was not the only silence. A sweep of
`crates/or_app_bridge/src/api/*.rs` for codes outside export and project, cross
checked against `apps/or_app/lib/`:

```
ASSET_INVALID_FILE                    0 occurrences
ASSET_UNKNOWN_KIND                    0
COMPOSITION_LEDGER_UNREADABLE         0
COMPOSITION_LEDGER_UNWRITABLE         0
COMPOSITION_NOT_FOUND                 0
COMPOSITION_RENDER_FAILED             0
COMPOSITION_SOURCE_UNREADABLE         0
MOTION_ASSET_EMPTY_SCENE              0
MOTION_ASSET_INVALID_JSON             0
MOTION_ASSET_INVALID_VALUE            0
MOTION_ASSET_NOT_SCENE                0
```

Eleven refusal codes a person can be handed, and not one string in the app. Had
the panel started displaying the exception's message, it would have shown
`the source cannot be read back after the render: ...` or a bare identifier — text
written for whoever composed the programme, in a log's voice.

That is the same defect the export round closed for seventeen export codes, and
the fix is the same one: the code gets a sentence from the one table every
surface asks.

## What shipped

`apps/or_app/lib/project/project_error_message.dart` — moved out of `shell/`,
because `screens/` cannot import from `shell/` and the panel needs it. Eleven
sentences added:

| Code | Sentence |
|---|---|
| `COMPOSITION_NOT_FOUND` | That link is no longer in the project. Close the panel and open it again. |
| `COMPOSITION_LEDGER_UNREADABLE` | The record of which clips came from code or a scene could not be read. The links it held cannot be listed until it is repaired. |
| `COMPOSITION_LEDGER_UNWRITABLE` | The render finished, but the record of what it was made from could not be written, so this link will still read as out of date. |
| `COMPOSITION_RENDER_FAILED` | The render did not finish. The link still points at the file it rendered before, so nothing on the timeline changed. |
| `COMPOSITION_SOURCE_UNREADABLE` | The source was rendered but could not be read back to record what it contains, so this link will still read as out of date. |
| `ASSET_INVALID_FILE` | That file is not an asset this build can open. |
| `ASSET_UNKNOWN_KIND` | That asset is a kind this build does not know how to place. |
| `MOTION_ASSET_NOT_SCENE` | Only a saved scene can be opened in the scene editor, and that asset is not one. |
| `MOTION_ASSET_EMPTY_SCENE` | The saved scene has no scene document in it, so there is nothing to open. |
| `MOTION_ASSET_INVALID_JSON` | The saved scene could not be read: it is not JSON this build understands. |
| `MOTION_ASSET_INVALID_VALUE` | The saved scene has a value its own parameter does not allow. |

Each names a move rather than an internal state, because that is the only thing
the person can act on.

`apps/or_app/lib/screens/composition_panel.dart` — the row now keeps `_answer`
and draws it as its own line, keyed `composition-answer-<id>`, *beside* the state
and not instead of it. Replacing the state with the answer was the first attempt
and it was wrong for a reason a lane caught immediately: the state is the
ledger's truth about the file and the answer is what the press said. One
replacing the other would mean a person could see what the link is or what
pressing did, never both.

```dart
    try {
      final answer = await render();
      if (mounted) setState(() => _answer = answer.label);
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _answer = projectErrorMessage(error));
    } catch (error) {
      // Anything that is not a bridge refusal still has to be visible.
      if (mounted) {
        setState(() => _answer = 'The render did not finish: $error');
      }
    } finally {
```

The catch-all is the part worth arguing for. Without it, an exception the bridge
did not model would leave the row silent *and* the exception unhandled — the
person sees a button that does nothing and the log sees nothing either. Wrong in
both directions at once is worse than either.

## Proven red

Each was measured by reverting only the named line, then restoring from
`/tmp/panel.done` and `/tmp/pem.done`:

| Mutant | Result |
|---|---|
| the declined answer dropped (`if (false)`) | `a render with nothing to do says so on the row` RED |
| the engine text shown instead of the sentence | `a refused render says what the engine said` RED (`the engine text must not be the sentence the row shows`) |
| all seven new composition and asset sentences removed | `COMPOSITION_NOT_FOUND must have a sentence of its own, not the engine's` RED |
| the catch-all branch deleted | `an unrecognised failure must still reach the person who pressed it` RED |
| `COMPOSITION_RENDER_FAILED` removed from the table | the refusal lane RED on `The render did not finish` |

The existing lane was extended rather than replaced: it still asserts the row
stays stale and no exception escapes, and now also asserts the reason appears.

## The spec clause this corrected

AC16 in `docs/specs/features/motionscene/spec.md` said:

> A render that failed MUST leave the row as it was.

Read as a requirement, that sentence *required* the defect. What it meant was
that a failure must not change the ledger's state, and the state is a different
thing from the report. It now reads:

> A render that failed MUST leave the row as it was AND MUST say what happened: a
> panel that stops its spinner and leaves the row unchanged is indistinguishable
> from a button that was never wired up, and it is what this panel did until the
> ledger's own refusal sentences were drawn. Every answer a render can give — it
> wrote a file, it declined because there was nothing to do, or it failed — MUST
> appear beside the row's state rather than instead of it ... A refusal code a
> person can be handed MUST read as a sentence naming the next step, from ONE
> table every surface asks.

A clause that reads as permission for a silence is worth more attention than one
that reads as a demand, because nothing fails when it is met.

## Gates

- `flutter analyze` -> no issues.
- `flutter test` -> **1021 passed / 6 skipped** (was 1017/6; +2 widget lanes, +2
  table lanes).
- `cargo test --workspace` -> not affected: no Rust changed.

## What this does NOT establish

- The motion panel's own errors (`motion_library_controller.dart`) still print
  `view.message.isEmpty ? view.code : view.message`. Those paths show the engine's
  message today; they do not fall through the table. Their codes are the
  `MOTION_INVALID_*` family, which this round did not survey.
- `or composition refresh` from a terminal already names the failure through
  `CliError::application_failure`, so the CLI half was never silent. Only the
  window was.
- No lane drives a real failed render end to end — the lanes hand the panel a
  throwing closure. A fixture composition whose scene does not validate would
  test the same code through one more layer, and that is worth doing when someone
  next touches the materialiser.
- The four `MOTION_ASSET_*` sentences and the two `ASSET_*` ones are asserted for
  presence and shape, not for wording quality. Only a person reading them can
  judge that.

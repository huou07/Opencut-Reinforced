# The automation editor, and two lanes that were already red

Date: 2026-11-17
Revision: `b49b8727`

## What this round closed

The previous round shipped gain and pan automation reachable **only from the
command line**. That is precisely the shape the mission forbids — "interactions
must be visual, undoable and not require CLI for basic UI features" — so this
round draws the curve in the inspector.

`apps/or_app/lib/screens/automation_editor.dart` is a new widget rather than a
reuse of the tone-curve graph. The axes are different: a tone curve maps 0..255 to
0..255, and an automation curve maps **seconds inside the clip** to millidecibels
or basis points. A shared widget would have had to lie about one of them.

### The decisions

- **The horizontal axis is the clip, not the sequence.** A curve belongs to the
  clip and travels with it when the clip moves or is trimmed, so drawing it on a
  timeline axis would be a picture of something the file does not store.
- **A press on empty space adds a handle and the same gesture drags it.** The
  editor keeps a working list per gesture because a pointer move can arrive before
  the parent has rebuilt with the previous move's points; reading `widget.points`
  each time would write back the list from before the press and lose the handle it
  just created. This is the same defect that bit the colour-wheel pad and the
  curve graph, in the same form.
- **Malformed text is dropped, never repaired.** This is the text the CLI writes;
  inventing a point the person did not type would put a shape in the file they
  never drew.

### One representation, not two

The bridge carries the curve as `seconds:value` text rather than a list of structs
because that is what a person reads and edits, and because it is the same form the
CLI accepts. Two representations could disagree; one cannot. `format_automation_curve`
prints seconds at the precision the rational actually needs, so a curve typed as
`0:0,1.5:-6000` reads back as the same text instead of `0.000000:0,1.500000:-6000`.

### Tests

Five widget tests in `apps/or_app/test/automation_editor_test.dart`: parse/sort/
format round-trip, six malformed shapes each dropped, press-then-drag in one
gesture, clear, and the two empty states (`flat` text, no Clear button).

## Two lanes that were already red, and are recorded rather than hidden

`flutter test` finishes at **677 passed / 2 failed**. Both failures predate this
round and were confirmed by stashing this work and re-running at HEAD:

```
widget_test.dart: an Apply that cannot convert a field says so next to the button
widget_test.dart: timeline selection supports Ctrl+D and zoom stays presentation-only
```

Both reach for `find.byKey(const ValueKey('inspector-visual-x'))` without the
inspector's row having been built. The inspector's list is lazy, so the row exists
only once it is on screen. `scrollUntilVisible` does not help: it requires its
target to exist before it starts dragging, and here the target does not.

The second one also reveals a real product behaviour worth naming: **adding a track
clears the clip selection**, so the inspector goes back to its empty state. A test
that taps "Add video track" and then types into a clip field is asking for a
control that is correctly absent.

This is a test-fixture defect, not a product defect, but it is still a red lane and
the mission's completion standard says a known failure cannot simply be left. It is
recorded here with its cause so the next round can fix it properly — by mounting
the inspector with the row already visible, or by scrolling with the raw scroll
position rather than `scrollUntilVisible`.

Two attempts were made and reverted: adding `scrollUntilVisible` before the first
access, and re-selecting the clip after adding the track. Both changed the failure
without reaching green, and an edit that is neither tested nor working is worse
than no edit.

## Gates

| Gate | Result |
|---|---|
| `cargo build --workspace` | 0 errors |
| `cargo fmt --all -- --check` | clean |
| `check-repo.sh` | PASS (1 267 files) |
| `flutter test` | **677 passed / 2 failed** (both pre-existing, above) |
| `flutter analyze` | clean |

No push, PR, tag or release.

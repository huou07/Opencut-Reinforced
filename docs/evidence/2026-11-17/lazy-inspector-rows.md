# A finder for a row that was never built

Date: 2026-11-17
Revision: `31bda664`
Closes: the two red `widget_test.dart` lanes reported in
`docs/evidence/2026-11-17/automation-editor-and-open-test-defect.md`.

## The measurement that found the cause

The two lanes asked for `inspector-visual-x` and threw `Bad state: No element`.
Rather than guess, the test was instrumented to print what the panel had actually
built:

```
size=Size(320.0, 339.6)  maxScrollExtent=6426.9
children=[CLIP, 1×, Playback speed, Play backwards, Hold this frame,
          ADJUSTMENT LAYER, Grades everything composited below this clip instead
          of drawing a picture of its own., TRANSFORM]
```

The inspector is **339 px tall against 6 426 px of content**, and the only rows
built at offset zero were the clip header, the playback-rate editor, the layer-kind
editor and the TRANSFORM heading. The `x` field itself was one row further down and
had never been built.

`scrollUntilVisible` cannot fix this: it takes its target as a `Finder` and
requires at least one element to start dragging from. A row that does not exist
cannot be scrolled to.

## The fix

`_scrollInspectorTo` walks the **scroll position**:

```dart
Future<void> _scrollInspectorTo(
  WidgetTester tester,
  Finder scrollable,
  ValueKey<String> key, {
  double step = 200,
  int limit = 40,
}) async {
  final position = tester.state<ScrollableState>(scrollable).position;
  for (var attempt = 0; attempt < limit; attempt++) {
    if (find.byKey(key).evaluate().isNotEmpty) return;
    final before = position.pixels;
    final next = (before + step).clamp(0.0, position.maxScrollExtent);
    if (next == before) return;
    position.jumpTo(next);
    await tester.pump();
  }
}
```

It stops when the widget exists or a step moves nothing, so it cannot spin on a
row that will never be there.

## The second lane taught something about the product

`timeline selection supports Ctrl+D…` taps "Add video track" and then typed into a
clip field. **Adding a track clears the clip selection**, so the inspector was
correctly showing its empty state — the test was asking for a control that is
properly absent. It now selects the clip again, which is what a person does.

## Correction to the previous round's note

The previous round recorded both lanes as "pre-existing, not from this change".
That was right about that round and wrong about the cause: the lanes were red
**because an earlier round added the `ADJUSTMENT LAYER` section above `TRANSFORM`**
and pushed the transform field past the fold. So they were not a flake and not
random — they were a real layout consequence, and the note "not from this change"
should have said "not from this round, but from this campaign".

The lesson worth keeping: when a lane breaks after a layout change and nobody can
say why, print what is actually on screen. The single line above answered in one
run what three attempts at editing assertions had not.

## Gates

| Gate | Result |
|---|---|
| `flutter test` | **679 passed / 0 failed** (was 677 / 2) |
| `flutter analyze` | clean |
| `cargo build --workspace` | 0 errors |
| `cargo fmt --all -- --check` | clean |
| `check-repo.sh` | PASS (1 270 files) |

## Incident recorded: a wrong stash was popped

While investigating, `git stash pop` restored **`stash@{0}`**, an old entry from
`f1f4c8c7`, instead of the entry this round had just pushed. That left
`crates/or_core/src/timeline.rs` conflicted (`UU`) with two conflict markers and
broke the Rust build for three test runs.

Recovered by rewriting the file from `git show HEAD:crates/or_core/src/timeline.rs`
and `git reset -q --` it, then confirming `cargo build --workspace` had zero
errors. Nothing was lost, but the lesson is worth writing down: **`git stash pop`
with no index takes the newest entry, which is not necessarily the one this round
pushed when the list already held seventeen old entries.** Prefer
`git stash push -- <paths>` and pop the specific ref, or avoid the round trip
entirely by copying the file aside.

No push, PR, tag or release.

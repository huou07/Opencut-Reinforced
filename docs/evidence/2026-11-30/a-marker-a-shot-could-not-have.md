# A marker a shot could not have, hidden by a rule about a type that does not exist

Occurred: 2026-11-30

## The claim that hid the control

Three places said the same thing about markers inside a sequence, and all three were wrong in the
same way — they described the BRIDGE and reported it as the ENGINE:

```dart
// editor_timeline_panel.dart
/// A sequence has no markers (the engine refuses to record one anywhere but the project's
/// own timeline) and no bus routing …
bool get _isRoot => editTarget.isRoot;
```
```dart
// timeline_sequence_view.dart
/// No markers: recording one demands the ROOT timeline by construction
/// (`CompositionFrame::record` refuses a timeline that is not the project's own), so a
/// sequence has none and the panel must not offer to add one.
final ProjectTimelineMarkerPage? markerPage;
```

`grep -rn "CompositionFrame" crates/` returns **nothing**. The type does not exist anywhere in
this tree. The sentence was not a description of a rule; it was a description of a memory.

Meanwhile `SEQUENCE_EDIT_COMMANDS` contains `TIMELINE_MARKER_ADD_ID`, and a marker added inside a
sequence through the terminal lands there — `or timeline in-sequence --do timeline.marker.add`
worked the whole time.

## What was actually missing

Two things, both on the bridge side, neither a policy:

1. no scoped marker verb — every other clip and track control had one;
2. `SequenceTimelineView` carried tracks and clips and **not** markers, so the window had nothing
   to draw and nothing to answer "does this level have markers" with.

## The fix

* `ProjectHostHandle::add_sequence_marker(project_id, project_instance_id, expected_revision,
  sequence_id, timeline_time, label)` — routed through the ONE scoped door
  (`run_sequence_command`), so it cannot grow its own copy of the allowed-verb list, the schema
  version or the revision rule.
* `SequenceTimelineView.markers: Vec<TimelineMarkerState>` (was absent) and
  `ProjectSequenceTimelineView.markers` behind it; the Dart model gained `markers`, defaulting to
  an empty list at the wire.
* `SequenceTimelineView.of` builds a REAL page from those markers, and `null` is no longer the
  answer for a level that can hold them.
* The panel gates **Add marker at playhead** on `widget.onRequestMarker != null` rather than on
  `_isRoot`; the screen routes it to the sequence's verb while a shot is open, then reloads the
  shot.

## What the lanes hold

| claim | lane |
|---|---|
| a marker added from a drill-in lands IN the sequence and not the root | `a_marker_added_from_a_drill_in_lands_in_the_sequence` (bridge, **proven red** by returning a failure before the door) |
| a sequence carries its markers and still no buses | `a_sequence_carries_its_own_markers_and_no_buses` (Flutter) |
| an empty sequence answers an EMPTY marker page, not `null` | `a_sequence_with_no_markers_answers_an_empty_page_rather_than_nothing` |

The Flutter lane is worth noting on its own: the previous version,
`a sequence states no markers and no buses`, **asserted the false claim** and passed for as long as
the claim was believed. A lane can hold a mistake in place as firmly as it holds a fact.

## What this does NOT claim

* **Buses are still absent at that level, and that is real.** The flattening ignores a held
  timeline's routing, so `validate_sequence_registry` refuses one that states a bus. The lane
  keeps asserting it, which is why the marker half could be corrected without losing the
  coverage the old lane had.
* **The shell still decides the session, the screen decides the sequence.** The handler takes the
  id rather than reading it; the shell has no business knowing what the timeline panel draws.

## The marker's own menu, which still reached the root

Drawing a sequence's markers exposed the next half. The ruler's marker menu calls `onMoveMarker`,
`onRenameMarker` and `onDeleteMarker`, and all three were wired to the ROOT verbs. A marker id is
a UUID, so a collision with a root marker is unlikely — which is precisely why this would have
read as "the delete did nothing": the root had no such marker, the verb refused, and the row on
screen stayed.

Three scoped doors (`move_sequence_marker`, `rename_sequence_marker`,
`delete_sequence_marker`), each through the one scoped entry point, and the screen routes the
three callbacks by scope: outside a drill-in they are the root verbs unchanged.

One lane runs the whole set inside a shot — add, rename, move, delete — and asserts the ROOT
marker list is empty afterwards, which is the half that fails if any door reached the wrong table.

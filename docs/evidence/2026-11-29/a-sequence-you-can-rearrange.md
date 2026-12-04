# A sequence you can rearrange

Date: 2026-11-29

## What the panel could do, and what that reads as

Before this: add a track, put a title in, take a clip out. After: those three, plus **move a
clip** and **trim either edge of one**.

The gap was not a missing engine verb. `timeline.clip.move` and `timeline.clip.trim` have
existed since the root timeline did, and `timeline.sequences.command` routes any of the
twenty-four timeline verbs into a named sequence. The panel simply offered three of them. A
person could open a shot, see its contents, and change almost nothing — which reads as a
read-only panel with two buttons rather than as an editor.

## Two decisions worth recording

**Time is asked in SECONDS.** A rational is the project's time, not a person's. Asking for
`numerator` and `denominator` fields would make everyone who wants "one and a half seconds" do
division at the door. The dialog takes seconds and answers an exact rational composed from the
typed thousandths — `1.5` becomes `3/2`, `0.001` becomes `1/1000`. Three decimals is finer
than a frame at every rate the engine accepts.

Two details of that parser are deliberate:
- `1.2345` is **refused**, not truncated. Four decimals would mean silently moving a clip to a
  time the person did not type.
- The initial value is ROUNDED DOWN for display. A value the field cannot show exactly must not
  be shown as a bigger number than it is, or the person confirms a move they did not ask for.

**Trim is a fixed one-second step, not a drag.** The panel is a list; a drag would be a second
gesture language beside the timeline's, with its own snapping and its own edge targets. One
second is enough to shorten a shot, which is what somebody opening a sequence's contents wants.

## The bridge's arguments come from the engine

Both new verbs take their inner `arguments` from
`CommandEnvelope::move_timeline_clip(...).arguments` rather than spelling a JSON object:

```rust
let arguments = CommandEnvelope::move_timeline_clip(
    described.summary.project_id, …, clip_id, track_id, timeline_start,
).arguments;
```

A hand-written argument object is a second definition of a shape the engine publishes, and the
two go stale independently — this project has paid for that lesson more than once. Taking the
envelope's own `arguments` means a field added to `move_timeline_clip` reaches this door the
day it reaches the root one.

## Lanes

| claim | lane |
|---|---|
| a clip moved inside a sequence lands at 10 s | `a_clip_moved_inside_a_sequence_moves_inside_the_sequence` |
| …and the root timeline is still empty | same lane |
| a clip trimmed to 2 s is 2 s long | `a_clip_trimmed_inside_a_sequence_is_trimmed_inside_the_sequence` |
| the row offers a move and two trims | `the row offers a move and two trims` |
| the move names the clip and its current start | `moving a clip names the clip and its current start` |
| the trims forward the engine's own edge words | `trimming names which edge` |
| absent rather than inert without a session | `with no session the controls are absent, not inert` |
| seconds parse exactly and reduce | `clip_time_dialog_test.dart`, 7 lanes |

**Proven red** two ways: sending the move a hand-spelled argument object made the clip stay at
0 (`left: 0` against `right: 10`), and hiding the move control with `if (false && …)` failed
both widget lanes that touch it.

## What this does NOT claim

- **Not that a sequence can be edited like a full timeline.** The panel still has no drag, no
  snapping and no multi-select; those live in the timeline, and the drill-in that would bring
  them inside a sequence is R16's remaining gap.
- **Not that trimming handles every edge case.** A trim that would cross the neighbouring clip
  is refused by the ENGINE's overlap rule and reported through the same error path as the root
  timeline's.

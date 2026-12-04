# What a sequence holds

Date: 2026-11-29
Matrix row: 37, nested/compound sequences

## What was wrong

A compound clip is one block on the timeline. What it draws is a timeline the person
authored and then lost sight of: place two compounds of two different sequences and the
timeline shows two identical rectangles. The frame tells you what a sequence looks like
at the playhead and nothing about what is IN it, so a clip placed against the wrong
sequence is invisible until somebody watches the whole thing.

The engine could always answer the question — `project.sequence.timeline` exists because
the renderer needs it to draw a compound clip. Nothing outside the renderer could ask.

## What shipped

- `ProjectHostHandle::sequence_timeline(sequence_id)` in `crates/or_app_bridge/src/api/project.rs`,
  answering `ProjectSequenceTimelineView` / `ProjectSequenceTrackView` from
  `crates/or_app_bridge/src/api/views.rs`.
- `ProjectHostHandle::run_sequence_command(sequence_id, command_id, arguments)` in
  `crates/or_app_bridge/src/api/timeline.rs` — the window's door to
  `timeline.sequences.command`, which had no caller outside the CLI.
- `ProjectGateway::sequenceTimeline` / `::runSequenceCommand` and the
  `ProjectSequenceTimeline` / `ProjectSequenceTrack` models.
- `apps/or_app/lib/screens/sequence_contents_panel.dart`, shown where the inspector is
  on desktop and in the inspector sheet on a narrow window.
- A **Show sequence contents** entry on a compound clip's own menu — and only on a
  compound clip's.

## Three decisions worth keeping

**Whole, not paged.** The root timeline pages its clips because it can hold a hundred
thousand. A sequence is bounded by what fits in one document, so the read answers every
track and every clip at once. A paged drill-in would need its own paging UI for a
timeline a person can see in one screen.

**Not a second editor — and not a read-only one either.** The first draft of this panel
was a pure read, and that left `run_sequence_command` with no caller: a door nothing walks
through is the vacuous surface this project keeps paying for. The empty state made it
concrete — "this sequence is empty" is a fact a person wants to act on, and the panel gave
them nothing to act WITH.

So the panel offers exactly the two edits that carry no spatial rule: adding a track, and
taking a clip out. Both dispatch through `timeline.sequences.command`, so validation,
capacity bounds and the undo entry are the timeline's own; a stack edited here undoes the
same way it does there.

What it still refuses is the spatial half — no move, no trim, no ripple. Those answer
"where", and where is a question only a timeline lane can put to a person: a list of rows
with durations has no playhead to ripple from and nothing to snap to. Offering them here
would be a worse answer to a question the timeline already answers well.

**Empty is not unknown.** "This sequence is empty" and "that sequence could not be read"
are different answers. The first is a fact about the project; the second is a fact about
the read, and drawing the first for the second hides a removal that another window
performed.

## What the lanes prove

| Claim | Lane |
|---|---|
| a sequence's own timeline is readable with the tracks inside it | `crates/or_app_bridge/src/api/timeline.rs::a_sequences_own_timeline_is_readable_with_the_tracks_it_holds` |
| a sequence the project lacks is refused, not answered empty | `...::a_sequence_the_project_lacks_is_refused_rather_than_answered_empty` |
| a media clip is named by its file, never by its media id | `apps/or_app/test/sequence_contents_panel_test.dart` |
| a title shows the words a person wrote | same file |
| an empty sequence says so rather than drawing a blank panel | same file |
| the counts state what the sequence holds | same file |
| a failed read names the reason instead of looking empty | same file |
| a locked track says it is locked | same file |
| a nested compound names the sequence it draws | same file |

## Proven red

The read lane was first written by building the scoped command envelope by hand, and it
failed with `UnsupportedCommandSchema` — the OUTER envelope had been given the INNER
command's schema version. That is the kind of mistake a door exists to prevent, so the
lane now goes through `run_sequence_command` and the door derives the outer version from
a real constructor instead of a literal.

Substituting `shader.add` for `timeline.track.add` inside the door made the lane fail with
the engine's own sentence: `that command cannot be run inside a sequence`. The allow-list
is enforced where it is declared, not in a copy.

## The verb the panel guessed was wrong

`remove_sequence_clip` was first written against `timeline.clip.remove`, which does not
exist — the timeline's own verb is `timeline.clip.delete`. The failure was not a wrong
result but a misleading one: the scoped verb refused with "that command cannot be run
inside a sequence", which reads as a policy refusal for a verb that simply is not there.

The lane caught it because it asserts the CLIP IS GONE afterwards rather than asserting
the call returned success. A lane that trusted the action's own answer would have passed.

That is also the reason `add_sequence_track` exists as a bridge verb rather than the panel
posting a `timeline.track.add` argument object: a track's id is the engine's to mint. The
window never shows it, and two windows racing would each believe they had picked a fresh
one.

## What this does NOT claim

- There is still no drill-in EDITOR in the window. The panel reads; the timeline is not
  swapped for the sequence's, so a person cannot drag a clip inside a sequence from here.
  `or timeline in-sequence` and `timeline.sequences.command` are the editing surface.
- The panel does not draw a timeline: it lists tracks and clips with their durations.
  A scaled strip is a different piece of work with its own layout problem.
- A compound clip inside a compound clip names its sequence by ID rather than by the
  sequence's name, because the read answers one level and the name of the deeper
  sequence is not in it.

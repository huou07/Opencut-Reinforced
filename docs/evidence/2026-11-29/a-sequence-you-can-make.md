# A sequence you can make

Date: 2026-11-29

Host: `debian` (i5-13500T, Debian 13).

Increment: capability-matrix row 37, second half. The first half (`45800c45`) shipped
the model and the format; this one gives them a command surface, so a person can
create a sequence, see it, and remove it — and the removal cannot leave the project
in a state the encoder refuses.

## The verbs, and why they are two rather than one

`timeline.sequences.create` takes the three things decided before drawing in a
sequence — its name, its frame rate and its canvas — and holds an empty timeline
with them. `timeline.sequences.remove` takes an id.

The alternative was one `timeline.sequences.set` taking the whole registry, the way
`timeline.buses.set` does. It was tried first and rejected: a bus set is a small list
of small values, while a sequence carries a WHOLE TIMELINE, and a timeline is not a
command argument — it is edited clip by clip through the commands the root timeline
already uses. A whole-set write would have meant a client posting an entire nested
timeline in one request, or a command that could only ever create empty sequences
anyway while some second verb did the deleting.

Two verbs also let each refusal be about one thing. A name that is blank or too long
is a fact about the name. A removal that a compound clip still depends on is a fact
about the project, and it is refused by name.

## The refusal that makes the project saveable

`timeline.sequences.remove` REFUSES while any clip still names the sequence.

This is not politeness. The encoder already refuses a dangling reference — that was
`45800c45` — so a removal that left one would produce a project that could not be
saved. Refusing at the command means the person hears "a clip still draws that
sequence" while the clip is on screen, rather than "this project cannot be saved" an
hour later with no indication of which clip.

## The bug this increment found in its own undo

The first version's change set carried `{ id, name }` per sequence — enough for a
client to redraw a picker. The undo lane failed immediately with `HistoryConflict`:
undoing a CREATION must restore a sequence the project no longer holds, and those two
fields do not describe one.

It now carries the sequence's DURABLE timeline (`SequenceRow { id, name, timeline }`,
where `timeline` is the same JSON the project file uses) and rebuilds the domain value
through `sequence_from_durable`, which runs the same validation a load does. That
matters: an undo path with its own laxer reader is a way to restore a state no file
could produce.

`StagedHistoryChange::SetSequences(Vec<HeldSequence>)` stayed domain-typed. It never
serialises, so it does not need the durable shape, and making it durable would have
meant a second conversion on the hot path.

## What a client can see

`project.sequences` answers one summary per sequence: id, name, track count, clip
count, frame rate and canvas. Deliberately NOT the inner timelines — a picker that
cost as much as opening the project would be a picker nobody opens.

## The lanes

| Claim | Lane |
|---|---|
| A created sequence holds its trimmed name, rate and canvas | `a_created_sequence_is_held_with_its_name_rate_and_canvas` |
| A blank name, one over 200 bytes and a duplicate id are refused | `a_sequence_refuses_a_name_it_cannot_show` |
| Create and remove are each ONE undo step, and redo re-applies | `creating_and_removing_a_sequence_is_one_undo_step_each` |
| A sequence a compound clip draws cannot be removed | `a_sequence_a_compound_clip_draws_cannot_be_removed` |
| A compound clip naming a sequence the project lacks is refused | `a_compound_clip_naming_a_sequence_the_project_lacks_is_refused` |
| A compound clip may not sit on an audio track | `a_compound_clip_may_not_sit_on_an_audio_track` |
| The three CLI verbs create, list and remove | `crates/or_cli/tests/semantic_cli.rs::timeline_sequences_are_created_listed_and_removed` |
| The three refusals read as sentences | `apps/or_app/test/project_error_message_test.dart` |

## Two gates that failed and were right to

Both are catalogue lanes that compare a hand-written list against the live catalogue
(`crates/or_core/src/application/tests/project.rs`,
`crates/or_ipc/tests/local_transport.rs`). Adding two commands and a query broke them
by design — that is what makes them worth having. A third lane
(`the_timeline_help_and_its_refusal_name_the_same_surface`) failed because the help
text and the "unknown timeline action" sentence must list the same verbs; the three
new ones had to be added to both.

That last lane is worth keeping in mind: it is the reason `or timeline --help` and
the refusal cannot drift apart, and it caught this increment rather than a person
noticing months later.

## What this does NOT claim

- **No command inserts a compound CLIP.** `timeline.clip.insert_content` accepts one
  (the lanes use it), but nothing wraps it in a verb, so there is no `or timeline
  insert-compound` and no UI action. Row 37 stays PARTIAL.
- **The preview does not draw a sequence.** A compound clip draws nothing yet, which
  is the next increment.
- No sequencer UI: no drill-in, no thumbnail, no picker in the app. The query exists
  so one can be built.

# A sequence you can put something in

Date: 2026-11-29

## The dead end

The window could do four things with a sequence and not the fifth:

| can | door |
|---|---|
| make one | `create_timeline_sequence`, `SequenceNameDialog` |
| list them | `project_sequences` |
| read what it holds | `sequence_timeline`, `SequenceContentsPanel` |
| add a TRACK inside it | `add_sequence_track` |
| take a CLIP out | `remove_sequence_clip` |
| — | **put a clip IN: nothing** |

So a person could make a sequence, open it, add a text track, and then look at "no clips"
for ever. The compound clip drawing it stayed transparent — and transparent is exactly the
wrong symptom, because it looks like a render bug rather than a missing button.

The CLI could do it (`or timeline in-sequence`), which is why the engine was never the
problem; the window simply had no door.

## The fix, in three parts

**One typed verb.** `ProjectHostHandle::insert_sequence_text_clip(sequence_id, track_id,
start_num, start_den, duration_num, duration_den, text)` builds the engine's own envelope
through `ClipSettings::Visual(VisualSettings::default())` and `ClipContent::Text`, then
routes it through `run_sequence_command`. Spelled with serde rather than as a JSON literal:
a literal is a second definition of a shape the core owns, and it fails at the ENGINE with
an arguments error instead of at the caller.

The bridge mints the clip id, exactly as `insert_timeline_clip` and
`insert_timeline_compound_clip` do — a caller that had to invent one would be a second
generator of an identifier the engine already owns.

**A title, not media.** A media clip needs a `MediaId` from the library plus a source range,
and the panel that would offer those is the timeline itself. A title is what a person can
type with nothing else on screen, and it is enough to stop a sequence being an empty
rectangle.

**A button that is reachable from both states.** This is where the first version was wrong,
and the lane said so: the button went inside the *empty sequence* branch, so a sequence with
a text track and no clips on it — the state a person is actually in after adding the track —
had no button at all. A sequence with a track is not empty. The offer moved above the track
list, where both states reach it.

## The lanes

`a_title_inserted_inside_a_sequence_lands_in_the_sequence_and_not_the_root` — the clip lands,
its content kind is Text, and **the root timeline stays empty**. Without that third clause
the lane would pass if the verb had edited the wrong timeline, which is the exact failure the
scoped verb's swap exists to prevent.

`sequence_title_insert_test.dart`, three widget lanes:

- a text track offers the button, and it names **that** track;
- no text track means **no button**, with the add-track buttons still on screen (absent, not
  disabled — a disabled button whose reason has to be guessed is worse than none);
- a title appended to a sequence holding a three-second clip starts at **three seconds**, not
  zero. Starting at zero lands on top of what is there and is refused as an overlap, so the
  button would disappear the moment the sequence had content.

**Proven red two ways:** pointing the verb at an empty sequence id (`the title landed:
"timeline ID must be a UUID"`), and suppressing the button (`Found 0 widgets with key
['sequence-insert-title']` in two of three lanes).

## What this does NOT claim

- **Not that a sequence can hold MEDIA from the window.** It cannot. That needs a media
  picker inside the drill-in, and the panel that offers one is the timeline.
- **Not that a title can be EDITED inside a sequence.** The title is placed with default
  formatting and its text can be changed from the timeline once the drill-in editor exists;
  the scoped verb `timeline.clip.update_text` would be its door.
- **Not that the drill-in editor is done.** The panel still does not swap the timeline; that
  remains the row's last gap, now measured at 53 mutation callbacks.

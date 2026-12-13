# A sequence created from the page

`http://127.0.0.1:8737/`, 2026-12-14 06:50.

The timeline's add menu (**Add a track, title, caption or marker**) now offers
"Add sequence clip…" on the page. With no sequence in the project, that opens a
**New sequence** dialog whose text input is a real `<input>` at `964,594`; typing a
name and pressing **Create** creates the sequence, and reopening the picker lists it
as **"Shot A · 0 clip(s)"** under a "Place a sequence clip" heading.

Clicking that row did not place the compound clip (the timeline's clip rows still
showed only the two media clips and no "Sequence contents" button appeared), so the
placement step is still open. What is measured: a browser can create a sequence
through the same dialog the window uses, and the picker reads it back.

## What the placement step actually does

`apps/or_app/lib/screens/editor_shell_preview_screen.dart:3855-3890`: the picker is a
`SimpleDialog` of `SimpleDialogOption`s. Choosing one pops the dialog with the
sequence, the shell then reads that sequence's own length
(`_sequenceContentLength`, falling back to five seconds with a sentence when the read
fails) and inserts a compound clip at the playhead on the first unlocked video
track. So a row that "clicks" but leaves the timeline unchanged means either the
click missed the option's own hit area (the semantics node aggregates the dialog's
text) or the insert was refused afterwards — the next probe should watch for the
error sentence after the click instead of assuming the row did nothing.

## The row pops the dialog and inserts nothing, without a word

Second run (2026-12-14 06:56): the picker's "Shot A · 0 clip(s)" row is a 280×64
node at `960,623`; clicking it closes the dialog, and 2.5 s later the timeline shows
no new clip, the inspector still says "Select a clip on the timeline to edit its
settings", no `Sequence contents` button exists, and no error or notice sentence is
in the semantics tree. Since the dialog only closes when the option was pressed
(`SimpleDialogOption.onPressed` pops with the sequence), the shell's insert path ran
and left no trace: either it returned early (no unlocked video track? a null read?
a refused edit) without telling anyone, or the insert silently did nothing.

That silence is itself the finding: an edit a person asked for that changes nothing
and says nothing is indistinguishable from a dead button. The next probe should
read the host's log and the page's snackbar at the moment of the click, and the
insert handler should grow a sentence for its early-return paths.

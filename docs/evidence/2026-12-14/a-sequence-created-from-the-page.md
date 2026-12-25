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

## The row DID place the clip; the page just did not select it

This section first said the picker closed the dialog and inserted nothing, silently.
That reading was wrong, and the applied project proves it: after `or recovery apply`,
`or timeline clips` on the video track lists two clips — the media clip at `0/1` for
`5/1`, and a second clip `938a7c5f-08db-4418-ba8a-429b46db5f15` whose content is
`{"type": "sequence", "sequence": ...}` at `5/1` for `5/1`. The compound clip was
placed at the playhead (5 s), right after the media clip, on the first unlocked video
track — exactly the code path described above.

What the page probe missed was the clip's own row: its label is long enough that the
probe's length filter dropped it, and the selection strip's **Sequence contents**
button needs the compound clip SELECTED — after placing, the previous clip stayed
selected, so the button was absent. "Nothing happened" was the probe's blind spot,
not the app's silence.

## It survived: the checkpoint held the page's work

The project's canonical file was still at revision 38 while a recovery checkpoint
(`.demo.orproj.or-recovery`) sat beside it at revision 40. `or recovery status`
called it `candidate` (base 38, recovery 40); `or recovery apply` reported `applied`
with `cleanup_pending: false`, and `or timeline sequences` on the applied file then
listed `Shot A` (id `5df6e082-9cde-4525-a69e-b5780d9448fa`, 0 tracks, 0 clips).

So the sequence a browser created is not a page-local illusion: it reached the
host's autosave checkpoint, survived the checkpoint decision, and is in the project
a later open reads. Originals were kept at `/tmp/demo-orproj-38.bak` and
`/tmp/demo-recovery-40.bak`.

The same file also settles the placement question for this run: the applied project
holds one sequence and the timeline's clips are unchanged, so the picker's insert
never reached the engine.

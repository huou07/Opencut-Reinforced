# A choice that could only write silence

**Date:** 2026-12-02
**Defect:** the export dialog offered **Export audio** for a project that makes no sound, said nothing
about it, and let the person pick a destination before the engine refused with `EXPORT_NO_AUDIO`.

## The engine half (shipped earlier the same day)

A WAV export of a soundless timeline wrote 192 000 bytes of zeroes and reported `STARTED`. Fixed by
refusing it at the gate (`!profile.writes_video() && program.audio_clips.is_empty()`), because the `wav`
profile writes no picture, so the file's entire content would be the mix and the mix is nothing.

## The half that made it a defect with a person in it

That refusal arrives **after** the dialog closes. Measured on the shipped dialog: the profile picker
offers `ExportProfile.values`, which includes WAV, for every project; the title reads
`selected.writesVideo ? 'Export video' : 'Export audio'`; the stem note says
"48 kHz stereo, 16-bit PCM. No picture is rendered, so this finishes far sooner…". Not one of those
three sentences asks whether there is anything to record.

So a person whose project is a title card and a video clip chooses "Export audio", is told it will be
quick, picks a file name, and then learns the project has no sound. Every fact needed to say so was
available before the dialog was drawn.

## What was missing, and why it was not obvious

The dialog already calls `previewState` for `contentEnd`. It could not answer "does this make sound"
from what it had:

- a TRACK's kind does not answer it — a **video** track can carry a clip with audio, and
  `clip_carries_sound` in `crates/or_app_bridge/src/preview.rs` says so;
- a compound clip's sound comes from inside its sequence, which the layout flattens in;
- the level meters are empty until a block has been mixed, which is the honest state for a meter and
  useless for a question asked before playback.

The answer already existed where the mixer sits: `program.audio_clips.is_empty()`. It was not reaching
any surface.

## Fixed

`PreviewSnapshot.carries_sound` and `ProjectPreviewStateView.carries_sound`, set in `SessionState` where
the programme is loaded (`state.carries_sound = !program.audio_clips.is_empty()`) — the same question
the export gate asks, answered once where the programme is in hand.

Dart `ProjectPreviewState.carriesSound` **defaults to true**, because a dialog that hid the audio option
on the strength of a guessed default would remove a working export. Only the engine's own answer clears
it.

The dialog now:

- draws `export-silent-project-note` in the Audio section — "Nothing on this timeline makes a sound, so
  there would be nothing in this file. Add an audio clip, or export a picture instead.";
- retitles itself "Nothing to export as audio";
- **disables Continue**, because a message a person can walk past is not a guard.

## Proven

- `the_state_view_carries_whether_the_programme_makes_any_sound` in
  `crates/or_app_bridge/src/api/project_preview.rs` requires the field to reach the VIEW, not just the
  snapshot — a fact recorded where nothing reads it is the failure this project keeps finding.
  **Proven red** by answering `true` always: `assertion failed: !preview_state_view(quiet).carries_sound`.
- The engine half is proven end to end from the earlier commit: with the branch disabled the same
  project answered `STARTED (silence written)` and wrote `bytes: 192000 non-zero: 0`.

## What this does NOT claim

- **No widget lane covers the dialog.** `_chooseExportOptions` in `apps/or_app/lib/shell/app_shell.dart`
  is not exercised by any test, and the shell takes enough collaborators that building one is a
  project of its own. The panel change is verified by `dart analyze`, by the 1 123 existing lanes still
  passing, and by the engine's refusal behind it — not by a lane asserting the note appears.
- That a project with an audio TRACK but no clips is handled well in the dialog. The engine refuses it;
  whether `carries_sound` is false for that shape follows from `audio_clips` being empty, which I
  reason about but did not drive.
- That `carries_sound` is right after an edit that ADDS sound without a re-load. It is set where the
  programme is loaded, so a dialog opened before the next load reads the previous answer.

# A sequence a person can place

Date: 2026-11-29

Host: `debian`.

Increment: row 37's UI surface. `9956c7b3` made the preview draw a compound clip;
this one makes a person able to put one on the timeline, and fixes two paths that
would have written the wrong thing.

## The picker

`or timeline insert-compound` existed, which is enough for a script and not enough
for an editor: a person placing a sequence clip knows the sequence by its NAME. So:

- `project.sequences` reaches the app through `ProjectHost::project_sequences()`
  (`crates/or_app_bridge/src/api/project.rs:1296`), answering a
  `ProjectSequenceListView` of `ProjectSequenceView { id, name, tracks, clips,
  sequence_frame_rate, sequence_canvas }`. A summary per sequence: a list that
  carried every inner timeline would make opening the picker cost as much as opening
  every sequence in the project.
- `ProjectHost::insert_timeline_compound_clip` places one, as its own verb rather
  than a `content` argument on the text one — a compound clip has no text, no font
  and no formatting, and a shared entry point would accept arguments it must ignore.
- The timeline's add menu gained **Add sequence clip…**, hidden rather than disabled
  when the screen has no way to place one.

## Two defects the surface exposed

**A sequence clip pasted as an empty title.** `TimelineClipClipboard.fromClip`
handled media and fell through everything else into the text branch, so copying a
compound clip produced a clipboard entry carrying `text: ''`. Pasting it called
`insertTimelineTextClip` and recreated the sequence as a blank caption — a clipboard
that silently changes what the clip IS.

Fixed by giving the clipboard a `sequenceId` and an arm of its own, and by teaching
`_pasteTimelineClip` to paste a compound clip as a compound clip on a video track.
Proven able to fail: with the arm disabled, the lane reports
`Expected: 'sequence-1' / Actual: <null>` and, for the second lane, that a clip with
no sequence was copied anyway.

**A clip that cannot say what it draws is not copied at all.** A compound clip whose
`sequenceId` is absent returns null from `fromClip`, the same way a media clip with
no source range does: recreating it would mean inventing a sequence reference.

## The leak that ran the build out of disk

`/tmp` is a 7.7 GB tmpfs on this host and it was FULL — 22 385 leftover `or-*`
fixture directories, 6.7 GB, from test lanes that create a scratch folder and never
remove it. It failed a `cargo expand` run with
`No space left on device (os error 28)` in the middle of regenerating the Dart
bindings.

Cleaning `/tmp` is not the fix; the fixtures that stay behind are. The inventory, by
creator count versus `remove_dir_all` count:

| File | creators | removals |
|---|---|---|
| `crates/or_app_bridge/src/preview.rs` | 7 | 13 |
| `crates/or_media/src/sequence_export.rs` | 2 helper fns | 7 |
| `crates/or_app_bridge/src/api/motion.rs` | 4 | 0 |
| `crates/or_tools/src/process.rs` | 6 | 10 |
| `crates/or_core/src/workspace.rs` | 2 | 2 |
| `crates/or_core/src/project_storage.rs` | 2 | 2 |
| `crates/or_app_bridge/src/api/effect_library.rs` | 3 | 3 |

The worst offender is a `scratch(name)` that keys the folder on
`process_id + name` and calls `remove_dir_all` at the START rather than the end: two
lanes with the same name in one process overwrite each other, and nothing is removed
when the process exits. That is the pattern to fix, and it is recorded here rather
than fixed in this increment so the increment stays one coherent change.

## What this does NOT claim

- No drill-in: a sequence clip cannot be opened to edit its inner timeline from the
  app. The query that would feed such a screen exists (`project.sequence.timeline`);
  the screen does not.
- A nested sequence's sound is still not mixed.
- The fixture leak is INVENTORIED, not fixed.

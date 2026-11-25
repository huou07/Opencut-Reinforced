# A sequence export replaces the folder it copies from

Date: 2026-11-25
Revision: `8c88a92f` (the increment this page describes is uncommitted on top)
Crates and files: `crates/or_media/src/sequence_export.rs`,
`crates/or_app_bridge/src/preview.rs`, `crates/or_app_bridge/src/api/project.rs`,
`crates/or_cli/src/commands.rs`, `apps/or_app/lib/shell/app_shell.dart`,
`apps/or_app/lib/shell/export_flow.dart`

## The gap

The capability matrix row `Dirty-region / partial re-render` ended with two named
gaps. One of them was reachable and the other was not:

| Gap | Verdict |
|---|---|
| no reuse for the encoded profiles | REFUSED: an MP4 is one inter-frame stream, so "part of a delivery" is not a thing the format can hold |
| re-exporting INTO the same folder renders everything because the writer refuses a non-empty folder | CLOSED by this increment |

The second gap had a shape that made it worse than a missing optimisation. The
engine already knew which frames had not changed — the render plan's per-clip
settings digests answer 317 of 18 000 frames for one graded clip on the
ten-minute fixture — and `reuse_plan` already refused in six named ways rather
than silently. What it could not do was accept the ONE folder a person actually
re-exports to: the folder the previous delivery went to. So the ordinary second
delivery — edit, export again, choose yesterday's folder — either renamed the
folder or rendered every frame, and the dialog said nothing about why.

## What ships

`check_sequence_destination` still refuses a non-empty folder, because that is
right for a first write. A refresh takes a different door:

- `or_media::sequence_refreshes_in_place(destination, reuse_from) -> bool`
  answers whether the two addresses are the same folder. It compares
  `fs::canonicalize` of both, not the strings, because `/a/seq`, `/a/seq/` and
  `/a/./seq` are one place; a string comparison would send a refresh down the
  first-write path, where it would be refused for being non-empty.
- `or_media::check_sequence_refresh_destination` allows a folder of frames and
  refuses anything else in it **by name** — replacing a folder would otherwise
  destroy a file the person never offered. The frame-name rule is the reader's
  own `is_frame_name`, so "what counts as a frame" has one answer rather than two
  that can disagree.
- `PngSequenceExportWriter::create_refreshing` moves the existing folder aside to
  `.{name}.or-sequence-held-{pid}` and then opens the writer normally. The old
  frames stay readable for the whole render, which is what the copy loop needs.
  `replaced_frames()` exposes where they went.
- `finish()` deletes the held folder only after the new sequence is published.
  A writer dropped without `finish()` renames the held folder **back**, so a
  failed refresh leaves yesterday's frames rather than an empty folder or half a
  sequence.
- `export_png_sequence` chooses its constructor from the caller's `reuse_from`,
  not from `reuse.source`. The distinction is load-bearing: an edit that touched
  every frame still means "this folder", and keying on the reuse decision would
  refuse a folder the destination check had just accepted.
- `apps/or_app/lib/shell/app_shell.dart`'s reuse doc said the opposite of all
  this ("A destination cannot also be the source — the writer refuses a folder
  that is not empty"), and the dialog's note now says that choosing the same
  folder again replaces it in place.

## Verification

Ten lanes, all measured green before the commit:

- `crates/or_media/src/sequence_export.rs::sequence_refresh_tests` — eight lanes:
  a folder of frames may be refreshed; a folder holding something else is refused
  by name; a file at the destination is still refused; one folder has one answer
  however it is spelled; a refresh reads the old frames until it publishes the new
  ones; a refresh that never publishes gives the old frames back; refreshing a new
  folder writes it.
- `crates/or_app_bridge/src/preview.rs::sequence_reuse_tests` — two more lanes on
  the end-to-end path: `an_export_can_refresh_the_folder_it_copies_frames_from`
  overwrites the first delivered frame with magenta `[255, 0, 255, 255]` and
  requires the second export's first frame to still be magenta, plus a plan
  sidecar beside the refreshed folder; `a_refresh_with_nothing_to_copy_still_replaces_the_folder`
  delivers with no plan at all and requires the folder to be accepted anyway,
  with the frame rendered afresh.
- `apps/or_app/test/widget_test.dart::delivering to the same folder again still
  copies what it can` — two deliveries to `/tmp/same-frames`, the second carrying
  `lastExportReuseFrom == '/tmp/same-frames'`.

Measured: `cargo test -p or_media --lib sequence_` → 12 passed;
`cargo test -p or_app_bridge --lib sequence_reuse` → 9 passed.

## Proven red

Six sabotages, each restored from a POST-edit copy (a pre-edit backup would have
deleted the feature and made the red run meaningless):

| Sabotage | Result |
|---|---|
| `sequence_refreshes_in_place` answering false | `a sequence must be able to refresh the folder it reuses from: "the image sequence folder is not empty; choose a new folder so the frames are not mixed with an older export"` |
| the non-frame check disabled | `a folder with notes in it is refused: ()` |
| the `finish()` cleanup of the held folder removed | `the frames that were replaced are gone once the new ones are in place` |
| `Drop`'s restore branch replaced by a delete | `the frame is there: Os { code: 2, kind: NotFound, message: "No such file or directory" }` |
| the writer keyed on `reuse.source` instead of `reuse_from` | `a refresh must not be refused for being non-empty` |
| the GUI dropping a reuse whose source equals its destination | `Expected: '/tmp/same-frames' / Actual: null` |

A seventh attempt did NOT go red and is recorded because it is the third time the
same lesson has been paid for: replacing `if destination == reuse_from` with
`if false` left the lane green, because the `canonicalize` branch below it still
matched. Keying on one branch is not removing the mechanism, and a green run
under a sabotage is evidence about the sabotage first.

## What is not claimed

- No reuse for an encoded profile. An MP4 is one inter-frame stream; `--reuse-from`
  still refuses anything but `--profile png`, and the CLI says why.
- No claim that a refresh is faster than a full render when nothing was reused. It
  still replaces the folder, which is why the acceptance line is "the folder is
  accepted", not "the export was quick".
- No cross-run cache of composited surfaces. The sequence folder is the cache.

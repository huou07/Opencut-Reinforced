# A delivery that was already made

Date: 2026-11-29
Matrix row: 176, dirty-region / partial re-render

## What was wrong

Row 176's own note ended with the sentence "no reuse for the encoded profiles (an MP4 is
one inter-frame stream)". That sentence is true about the mechanism people usually
imagine — copy the unchanged frames out of the previous file — and it hid the fact that
there IS an answer for the case that actually happens most: exporting again without having
changed anything. That export re-encoded every frame to produce bytes identical to the
file already sitting at the destination.

## The distinction the row was missing

Two different questions, and only one of them is hard:

- "*Which frames of this delivery are still the frames I would produce?*" — the hard one,
  and the answer for a stream is genuinely bad: an encoded delivery is one inter-frame
  stream, so taking part of it means re-muxing packets across a keyframe boundary this
  build did not choose, and the result would differ from what a straight render makes.
  This build still does NOT do that, and says so.
- "*Is this whole delivery the file this render would write?*" — the easy one, and it
  covers the common case. When every part agrees, encoding is pure cost.

So the decision is whole-file or nothing, and the honest refusal reason names which part
moved.

## What shipped

- `or_core::DeliveryRecord` — what a delivered file IS: the settings digest of its
  pictures, the profile, the quality, the encoder that actually wrote it, the size, the
  frame rate, and a SHA-256 over the published bytes.
- `or_core::DeliveryTarget::accepts` — the one decision, as a pure function, so the export
  and any future surface answer identically. `DeliveryReuse::Whole` or a sentence.
- `or_core::file_digest` — read in 64 KiB chunks rather than `std::fs::read`, because
  deciding whether to reuse a delivery must not cost the memory of re-rendering it.
- The export writes `<output>.delivery.json` beside its delivery, AFTER the bytes are
  published, and reads it before encoding a frame.

## Three decisions worth keeping

**The record is not the snapshot.** The snapshot describes the PICTURE and outlives any one
encoder. This describes the BYTES of one delivery, including which encoder path wrote it.
Two files on purpose: a person cleaning up one should not silently lose the other, and they
are read at different times.

**The encoder is part of the answer.** The same H.264 profile settles on `h264_vaapi` on
this host and would settle on something else on a machine with no VA-API. The bytes differ,
so a record that disagreed about the encoder describes a file this render would not
produce. That is also why the check sits AFTER the writer opens rather than before: the
encoder is only known once the writer has chosen, and asking earlier would mean a second
copy of the selection logic — which is exactly how two answers to one question start.

**The bytes are checked, not only the record.** A record beside a file somebody hand-edited
is a record describing a file that is gone. `file_digest` is compared before any reuse.

## What the lanes prove

| Claim | Lane |
|---|---|
| a delivery that matches every part is published as it stands | `or_core::render_snapshot::delivery_target_tests::a_delivery_that_matches_every_part_is_published_as_it_stands` |
| every difference names the part that moved | `...::every_difference_names_the_part_that_moved` |
| the pictures are named before the encoding | `...::the_pictures_are_named_before_the_encoding` |
| an encoder never recorded cannot be vouched for | `...::an_encoder_that_was_never_recorded_cannot_be_vouched_for` |
| a file's digest changes when one byte does | `or_core::render_snapshot::delivery_record_tests::a_files_digest_changes_when_one_byte_does` |
| a record round-trips and refuses an unknown field | `...::a_record_round_trips_and_refuses_a_field_it_does_not_know` |
| an edited delivery is not reused | `preview::delivery_reuse_tests::a_delivery_whose_bytes_changed_under_its_record_is_not_reused` |
| another encoder's delivery is not reused | `...::a_delivery_encoded_by_another_path_is_not_reused` |
| a file with no record is never reused | `...::a_file_with_no_record_beside_it_is_never_reused` |
| a second export of an unchanged project encodes nothing | `preview::desktop::delivery_reuse_export_tests::a_second_export_of_an_unchanged_project_encodes_nothing` |

## Measured

`a_second_export_of_an_unchanged_project_encodes_nothing` on the Debian host, a blank
320x180 10-frame MP4 through the real H.264 encoder:

```
OR_DELIVERY_REUSE first=0.135s second=0.022s bytes=2346
```

**6.1x on the second export of an unchanged project**, and the file is byte-identical
(2346 bytes both times). The remaining 0.022 s is not encoding: it is opening the FFmpeg
output context, which is what tells the decision which encoder this machine would settle
on, plus one SHA-256 over the delivered bytes.

That residual is the price of the check sitting where it does, and it is deliberate. The
cheaper alternative — deciding before the writer opens — needs the encoder selection
available as a pure function, which would be a second copy of the logic that picks between
hardware and software paths. Two copies of that decision is how a record comes to describe
a file this render would not produce, which is the failure this whole mechanism exists to
prevent. 22 ms against a full encode is the right side of that trade.

## Proven red

- The encoder comparison deleted: `every_difference_names_the_part_that_moved` and
  `an_encoder_that_was_never_recorded_cannot_be_vouched_for` both failed.
- The quality comparison deleted: `every_difference_names_the_part_that_moved` failed.
- The byte digest trusted without comparing it: `a_delivery_whose_bytes_changed_under_its_record_is_not_reused`
  failed — which is the mutant that matters, because it is the shape a "the record says so"
  shortcut takes.
- The record never written: `a_second_export_of_an_unchanged_project_encodes_nothing` failed
  with `the delivery left no record of itself`, against a real encode. Without that mutant
  the end-to-end lane would have proved only that two exports succeed.

## What this does NOT claim

- No frame-level reuse for an encoded delivery, and none is coming: the stream is the
  reason, not the effort. A project with one changed clip still re-encodes the whole file.
- The PNG sequence's frame-level reuse is unchanged and is a different mechanism
  (`reuse_plan`, `PngSequenceExportWriter::reuse_video_frame`).
- The record is not consulted for a WAV stem or a PNG sequence: those have their own
  reuse rules, and there is nothing to say about a stream that does not apply to them.
- The record does not carry the FFmpeg version or the codec build. A different FFmpeg on
  the same machine with the same encoder name would be assumed to write the same bytes;
  the digest is over THIS delivery's bytes, so the assumption can only be wrong in the
  direction of reusing a file the current build would not reproduce — which the digest
  cannot catch, because it is the old file's digest by definition.

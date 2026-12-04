# The two mechanisms a partial re-render needs

The previous slice made the plan able to say WHICH frames a change reaches:
`317 of 18000 frames changed since that plan (1.8 %)`. The matrix row stayed
PARTIAL and named the reason: *the exporter still loops `0..frame_count`, so the
plan is obeyed by nothing*.

Wiring that loop needs two things that did not exist, and neither of them is the
loop itself:

1. A way to put a PREVIOUS delivery's frame into the new one, and
2. A way to know a previous delivery's folder really holds the frames it claims.

## 1. Reusing a frame

`PngSequenceExportWriter::reuse_video_frame(&mut self, source: &Path, frame_index: u64)`.

The frame is **decoded and re-encoded**, not byte-copied. A byte copy is faster
and is wrong in a way nothing would catch: the staged sequence was written by
whatever writer version produced it, and what has to be identical is the PIXELS
a consumer sees, not the bytes a particular deflate level produced. Decoding
also lets the writer refuse a frame that is not 8-bit RGBA, because a matte
sequence cannot take an opaque frame silently.

`write_video_frame` already numbers by timeline index, so reuse keeps the plan's
index space.

## 2. Knowing what a folder holds

`inspect_sequence(folder) -> SequenceContents { present, unreadable }`, with
`SequenceContents::covers(count)`.

Read once, before anything is written: opening eighteen thousand files one at a
time during an export would discover a missing frame halfway through, after the
expensive part.

Three decisions:

- **Zero-based indices.** File names start at 1 because every tool that reads a
  sequence starts at 1; the plan counts frames from 0. Converting in one place
  is why `present` is zero-based — getting it off by one would reuse the WRONG
  frame for every frame, and every frame would still look plausible.
- **"Nothing else" is part of `covers`.** A folder holding MORE frames than the
  render needs is a folder from a LONGER version of the project; reusing from it
  would deliver frames the plan did not ask for.
- **An absent folder is not an empty one.** `read_dir` failing puts the reason in
  `unreadable`, and `covers` is false, so a caller cannot mistake "I could not
  look" for "there was nothing to find".

## Lanes

Six in `crates/or_media/tests/sequence_frame_reuse.rs`:

- `a_reused_frame_is_the_pixels_it_was_instead_of_a_new_render` — writes a frame
  with alpha 200, reuses it, decodes the published copy and compares the whole
  buffer. **Proven red** by forcing alpha to 255 on the way through:
  `a reused frame must carry the alpha it was given, not an opaque copy`, with
  `left: [12, 34, 56, 255, …] right: [12, 34, 56, 200, …]`.
- `a_file_that_is_not_png_is_refused_rather_than_turned_into_black`.
- `a_reused_frame_of_the_wrong_size_is_refused_by_the_writer_that_already_knows_its_size`.
- `a_sequence_reports_the_frames_it_holds_by_plan_index` — **proven red** twice:
  by leaking the one-based number (`left: [1] right: [0]`) and by loosening
  `covers` to `present.len() >= count` (`a folder holding MORE frames than asked
  for is from a longer version`).
- `a_folder_that_is_not_there_explains_itself_instead_of_looking_empty`.
- `a_stray_entry_is_named_rather_than_ignored`.

## 3. The exporter obeys it

`export_png_sequence` now takes the plan and the folder a caller named, decides
once with `reuse_plan`, and copies the frames the plan says are unchanged instead
of compositing them again.

`reuse_plan(plan, reuse_from, output_size, frame_count) -> SequenceReuse` is a
separate function so the DECISION is assertable without an export, and it refuses
on every input it cannot trust, naming the input:

- no folder named → "No earlier delivery was named, so every frame is rendered."
- no plan for this render → nothing to compare against;
- no plan beside the folder → `previous_plan_for` could not read it;
- a folder with an entry that is not a frame → the count of bad entries;
- a folder of another length or shape → both numbers, so a person can see which
  is wrong;
- every frame differing → "every frame differs from …, so nothing is reused."

A refusal is not a failure: the export renders everything and the job's detail
says why, because a reuse that silently degrades to a full render leaves nobody
able to tell a fast export from a broken one.

The delivery leaves `<folder>.plan.json` beside itself (atomic, after the frames
are published), which is the record the NEXT export compares against.

**Proven end to end, not just in the decision function:** the lane
`an_export_copies_the_frames_it_does_not_need_to_render` runs two real exports,
overwrites the first delivery's frame with magenta (a colour the programme cannot
draw), and asserts the second export's first frame IS magenta — a copy. Proven red
by making the copy loop do nothing: the frame comes back as the letter the
programme draws.

## What this is still not

- **No reuse for the encoded profiles.** An MP4 is one inter-frame stream; reusing
  part of it means re-encoding with cached source frames, which is a different
  mechanism with its own budget and its own correctness story.
- **No reuse across a destination change that keeps the same folder.** (Superseded
  2026-11-25: the writer now stages, moves the old delivery aside and swaps, so a
  re-export to the SAME place reuses and replaces it in place — see
  [a refresh in place](../2026-11-25/a-refresh-in-place.md).) At the time of this
  page the writer refused a folder that was not empty, so re-exporting to the same
  place rendered every frame.
- **No cache of composited frames between runs.** A sequence folder IS the cache;
  keeping decoded or composited surfaces in a process that has exited is not.
- **The session's memory of a delivery is not persisted.** The GUI remembers one
  per project for this session, so a restart forgets it — a re-export after a
  restart renders every frame, which is correct but not fast.
- **No pruning of the plan sidecars.** One is written per delivered sequence and
  nothing removes an old one.

## Surfaces

- **CLI:** `or export start --reuse-from FOLDER`, refused with a usage error for
  any profile that is not a PNG sequence ("only copy frames into a PNG sequence")
  and for a relative or non-existent folder, so a person meets the rule before an
  export is queued rather than after it fails.
- **GUI:** the export dialog shows one sentence, keyed `export-reuse-note`, only
  when the chosen profile can copy and the project has a delivery to copy from.
  The shell remembers the last sequence each project delivered in a
  `Map<String, String>` keyed by PROJECT ID — two open projects must not reuse
  each other's frames — and it is not persisted, so a restart forgets it.
- **One decision, two surfaces:** `_exportReuseFor(profile)` in `app_shell.dart`
  answers both "does the dialog promise a reuse?" and "what does the request
  carry?". Two expressions of one rule drift, and the failure mode is a sentence
  promising a fast path the request never asked for.

Lanes for the surfaces: `a sequence names the delivery it may copy frames from`
in `export_flow_test.dart` (**proven red** by dropping `reuseFrom` from the
request), and `the export dialog promises a reuse only when there is one` in
`widget_test.dart` (**proven red twice**: a `null` request under a shown sentence,
and a sentence shown for a profile that cannot copy — `Found 1 widget with key
[<'export-reuse-note'>]`).

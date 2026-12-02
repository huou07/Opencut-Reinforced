# A sequence through a recovery

**Date:** 2026-12-02
**Gap:** every recovery lane in `crates/or_core/tests/project_recovery.rs` exercised the ROOT timeline.
A held sequence is the part of the document the root does not walk — its own tracks, canvas and
frame rate live in a registry beside the timeline — so a snapshot that lost it would come back as a
project whose compound clip names nothing.

I did not assume it was broken. I drove it first.

## Driven by hand, four combinations

A scratch project in `/tmp`, a session, a sequence named "Shot" with a text track inside it, a
compound clip on the root drawing that sequence:

1. `session checkpoint` → **`Checked in at revision 3; a recovery can restore it.`**
2. `kill -9` the server (a crash, not a shutdown).
3. `recovery status` → **`candidate`**, `base_revision 1`, `recovery_revision 2` — the checkpoint
   survived a process killed by signal, which is the whole point of writing it beside the file.
4. `recovery apply` → **`Recovery applied and cleaned up.`**, and `recovery status` then says
   `none`, so a checkpoint cannot be applied twice.
5. A fresh session over the recovered file: **`sequences: [('Shot', 1, 0)]`** — the sequence and the
   track inside it came back.
6. `timeline remove-sequence` on that recovered project: **`TIMELINE_SEQUENCE_IN_USE`**.

Step 6 is the one I most expected to be wrong. The in-use rule reads the whole registry, and an
earlier defect in this exact area (`446bed49`) scanned only the root, so a recovery round trip is
the cheapest way to get a registry the live session never touched.

**Then I repeated 1–6 with a compound clip already placed**: the sequence's inner track survived, the
root clip still named the sequence by id rather than holding a copy, and the removal was still
refused. All four paths work.

## Why this is a lane and not a note

The behaviour was correct and **nothing tested it**. A page that says "I checked by hand" decays; a
lane does not. Two added:

- `a_held_sequence_survives_a_recovery_snapshot_and_apply` — a registry with a named sequence, a
  canvas and rate, a text track inside it, and a compound clip on the root naming it. After the
  round trip it asserts the sequence, its NAME, its inner track and kind, the root clip's
  `sequence_id()`, and finally `encode_project` succeeds — a project whose registry a load lost would
  be REFUSED there rather than saved and discovered later.
- `a_recovered_project_still_refuses_to_remove_a_sequence_a_clip_draws` — a fresh `ProjectSession`
  over the recovered file is asked the question a person asks by pressing remove, and must answer
  `TimelineSequenceInUse`.

**Proven red by making the writer drop the registry** — `sequences: document.sequences…` replaced
with `sequences: Vec::new()` in the `From<&ProjectDocument> for ProjectFileV17` impl:

    called `Result::unwrap()` on an `Err` value: InvalidRecoveryProject(InvalidV17Data)

That is the writer refusing a project whose registry no longer describes what the timeline draws,
which is the right failure: a lost sequence cannot be written, so it cannot be silently saved.

## A sabotage that hit nothing, recorded because it wasted a round

My first sabotage replaced `sequences: self.sequences.clone()` with `Vec::new()` and the lane **stayed
green**. That line is `forked_as` — the fork path — not the writer. **A sabotage that does not apply
is indistinguishable from one that cannot be seen**, which is the same lesson as the `EXPORT_ACTIONS`
edit earlier: the fix is to confirm the edit landed in the code the lane actually walks. `git
diff --stat` showed one line changed and it was the wrong line.

## What this does NOT claim

- That recovery preserves anything a person would notice beyond this. The page covers a held
  sequence and the clip that draws it; clips with linked groups, animated settings and transitions
  inside a sequence were not part of the fixture.
- That the CLI's `checkpoint` is a substitute for the app's autosave. It writes the same sidecar
  through the same door, but nothing schedules it.
- That a recovery is SAFE to apply over work done since the checkpoint. `RECOVERY_REQUIRED` blocks
  opening the project until somebody decides, and `apply` replaces the file — it is not a merge.

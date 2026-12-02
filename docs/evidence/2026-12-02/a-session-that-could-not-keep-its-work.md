# A session that could not keep its work

**Date:** 2026-12-02
**Defect:** two sessions on one project, the second loses the race — its save is refused, and before
this slice its edits could not be put anywhere. Closing the session discarded them.

## How it surfaced

I was looking for a hard case to break the save path, expecting to find nothing:

    A: add-track, project save            → "Project saved at revision 1."
    B: add-track (its base is revision 0)
    B: project save  → "the project file no longer matches the session's saved base"

That refusal is right: B's save would overwrite A's work. Then I asked the next question — *what does
B do now?* — and the answer was nothing:

- `session shutdown` refuses (`the session has unsaved changes`) and the only flag is
  `--discard-unsaved`, which is exactly the loss.
- `session checkpoint` refuses for the SAME reason the save did: `write_recovery_checkpoint` compares
  the file on disk against the base, deliberately, because a checkpoint applied over somebody else's
  save would overwrite it.
- `recovery` reports nothing, because no checkpoint was ever written.
- `project save` takes only `--attach`; there is no save-as.

**The window does not have this problem.** `apps/or_app/lib/shell/app_shell.dart:4569` calls
`autosaveCheckpoint`, so the app has been writing recovery sidecars all along. That is a *different*
door — `LiveProjectHost::autosave_checkpoint` — and `IpcRequest` had no variant that reached it, so a
headless session could not check in either. Two doors for one question, and the CLI had neither.

## Fixed

`session checkpoint` — writes the recovery sidecar without touching the project file. It is the door
the window uses, now reachable from the terminal:

    $ or session checkpoint --attach b.json
    Checked in at revision 1; a recovery can restore it.

    $ or recovery status --file p.orproj
    Recovery: Candidate / Base revision 0 / Recovery revision 1

And `session salvage --destination PATH` — writes the live document to a path the caller names:

    $ or session save      --attach b.json   → "the project file no longer matches…"
    $ or session salvage   --attach b.json --destination /tmp/b/kept.orproj
    Kept at /tmp/b/kept.orproj (revision 1).

The two are not redundant. `checkpoint` is refused in exactly the case that needs a rescue; `salvage`
is a plain copy with no lineage claim, so it cannot be refused for lineage reasons and cannot
overwrite anything the caller did not name. That is why the CLI got both rather than a relaxed
checkpoint — **loosening `write_recovery_checkpoint` would have been a data-loss bug in the name of
fixing one.**

Measured on the real case above: the kept file holds B's track (`011ae8bc…`) and `p.orproj` holds
A's (`be5ea7df…`). Two documents, neither overwritten.

## Lanes

- `crates/or_core/src/project_file_session.rs::tests::a_salvage_keeps_edits_the_file_no_longer_allows_saving`
  — asserts the work survives at the named path, the other person's file is **byte for byte**
  untouched, and `is_dirty()` still holds ("a salvage is not a save"). **Proven red** by salvaging
  `last_saved_project` instead of the live document: `left: "A" / right: "MINE"`.
- `...::a_salvage_into_a_read_only_folder_fails_without_touching_anything` — the failure side.
- `crates/or_cli/tests/semantic_cli.rs::a_session_keeps_work_it_cannot_save` — the whole path through
  published verbs, asserting both refusals first and then that the two documents disagree about their
  track kinds. **Proven red** by renaming the dispatch arm: `expected success for ["session",
  "salvage", …]`.

## Two wrong turns worth recording

1. My first SALVAGE attempt put `salvage_to` on `LiveProjectHost`, where nothing could reach it — the
   server holds a `ProjectFileSession`. It became dead code and clippy did not say so; `grep` did.
   Removed rather than left as an unused door.
2. The CLI lane first opened the second session AFTER the first one's save, which gave it a fresh
   base and nothing to refuse: `assertion failed: !save_refusal.status.success()`. The fixture was
   wrong, not the product — the loser must be opened before the winner saves.

## What this does NOT claim

- `salvage` does not RECONCILE anything. It writes a copy; merging two diverged documents is a
  different feature and is not built. A person opens the kept file and decides.
- There is still no save-as, so the saved copy becomes a second project file rather than a new base
  for the live session. Continuing to work in B after a salvage will refuse again.
- `checkpoint` writes only beside the project file (`.<name>.or-recovery`). A session whose project
  folder is read-only can checkpoint nowhere — that case needs `salvage` to a writable path.

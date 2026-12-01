# A sequence the terminal could not import

**Date:** 2026-12-01
**Commit:** the CLI sequence import, `motion asset import --frames N`

## The gap

The window could import a folder of frames into a motion scene — `siblingsOf`, the renumbering
at the door, the whole path. The TERMINAL could not: `or motion asset import --source PATH`
took a single picture, and a folder was refused with a signature error because a directory has
no PNG header.

Two doors to one feature, one of them missing, which is the same shape as the marker control
earlier this session — and the same cause: the window was built when the feature was, and the
species of user who types commands was never asked.

## The decision

`--frames N` turns the SAME verb into the sequence import, rather than adding a second verb.
The two differ only in what the source IS, and the person already knows which they have.
A separate `import-sequence` would make them choose between two words for one decision, and
`--pattern`, `--frame-rate` and `--first-frame` follow it naturally.

## The kind defect it exposed

An imported animation reported `"kind": "image"`. That is wrong in a way that matters: a still
is one picture however long it is on screen, and a sequence is a different picture at each
moment, so a consumer that branches on the kind would draw 90 frames as one.

`MotionAssetKind::Sequence` is now its own kind — wire spelling `sequence` — validated by
sharing the image arm (every image rule applies: safe path, digest, cover inside the folder,
an image node naming the asset) plus one rule of its own: a sequence MUST carry a frame
sequence on its scene asset, and a still MUST NOT. The two mislabellings are refused by name
(`MOTION_ASSET_MISSING_FRAMES`, `MOTION_ASSET_UNEXPECTED_FRAMES`).

## Verified end to end

    or motion asset import --library /tmp/seqcli/lib --source /tmp/seqcli/frames \
      --name Shot --frames 4 --width 8 --height 8 --seconds 1 --json

    { "frames": 4, ..., "motion_asset": { "kind": "sequence", ... } }

and `sequences/<id>/frame-0000.png` … `frame-0003.png` on disk. The lane
`motion_asset_import_takes_a_folder_of_frames_as_a_sequence` asserts the count, the kind and
that exactly one folder was staged; **proven red** by making the sequence branch unreachable
(`--frames` answering `None`), which sends the folder down the single-picture path.

## What this does NOT claim

- No `--json` door for a sequence on the `asset insert` side; the insert verb still takes an
  asset id.
- The window's import and this verb are two entry points to one import, not one entry point
  used twice. They share `MotionLibrary::import_sequence`, which is the part that matters.

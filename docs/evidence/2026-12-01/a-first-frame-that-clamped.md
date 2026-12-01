# A first frame that clamped

**Date:** 2026-12-01
**Defect:** `--first-frame 5` on a folder of three frames reported a file that was there.

## What happened

    frames/frame-0005.png, frame-0006.png, frame-0007.png
    or motion asset import --frames 3 --first-frame 5 ...
    -> MOTION_LIBRARY_MISSING_IMAGE: .../rendered/frame-0002.png

`frame-0002.png` was never in that folder and never claimed to be. The renumbering at the
import door reads `file_name(first_index + index)` — for `first_index 5` that is 5, 6, 7 —
but `file_name` CLAMPS to `count - 1`, and `count` is 3. So all three reads asked for index
2, and the third one asked a second time for a file the first read had already proved absent.

The clamp is right where it lives: `file_name` names the frame for a SCENE TIME, and a time
past the end draws the last frame. It is wrong for a caller naming a file it expects to
exist.

## The fix

`MotionAssetFrames::exact_file_name(index)` — no clamping, `count` not consulted — and the
staging loop uses it on BOTH sides (the source index and the target index). `file_name`
keeps its clamp and now delegates, so there is one spelling of the pattern and two policies
about the index.

## The lane

`a_folder_numbered_from_five_imports_and_is_staged_from_zero` imports 5/6/7 and asserts three
frames were staged, that `frame-0000.png` is among them, and that `frame-0005.png` is not.
**Proven red** by putting the clamp back:

    a one-based folder imports: MissingImage(".../rendered/frame-0002.png")

Verified end to end through the CLI as well: `--first-frame 5` now lists
`frame-0000.png`, `frame-0001.png`, `frame-0002.png` in `sequences/<id>/`.

## What this does NOT claim

- The pattern's WIDTH is still the caller's responsibility. A `%01d` pattern holding index 12
  writes `frame-12.png`, and the stage list would then contain a name the pattern cannot
  produce — a separate question from clamping, and not measured here.

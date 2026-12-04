# A Rive inside a scene

**Date:** 2026-12-01
**Row:** matrix "Rive" — its last named gap, "no Rive node in the MotionScene".

## The decision that had to come first

A scene node that draws a Rive artboard at a time has two possible routes, and only one of
them is open:

- **Link the runtime in.** `or_render` would call `rive::File::import` and draw. That is a
  second renderer in a process that has one, it puts the runtime on every build of the
  renderer, and it makes "OR starts and edits video with no Rive installed" false — the
  owner's own condition 2, and the reason ADR 0025 put the runtime in a companion.
- **Sample what the companion already writes.** It writes numbered PNG frames. A scene
  asset that names a folder plus a rate, and a node that draws the frame the scene time
  selects, needs no runtime at all: it is the image path the renderer already has, with the
  picture varying over time.

ADR 0026 records the second, and rejects a `Rive` node KIND on the way: a sequence draws a
picture, which is what `Image` already means; the new fact is only WHICH picture.

## What shipped

`MotionAsset` gained one optional field, so a version 6 scene parses unchanged:

```rust
pub struct MotionAssetFrames {
    pub count: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub pattern: String,   // exactly one %0Nd
}
```

- `MotionAssetFrames::pattern_is_one_conversion` — exactly one `%0Nd`, with a WIDTH. A bare
  `%d` is refused because it makes `frame-0` and `frame-00` the same name, and `%%` is
  skipped because an escaped percent is a literal.
- `MotionAssetFrames::file_name(index)` — the pattern with the index substituted, clamped.
- `MotionAssetFrames::index_at(time)` — the frame a scene time selects.
- `MotionInstruction.frame_index` — resolved where the instruction is BUILT, so the
  rasteriser stays a function of the instruction and never has to know what time it is.
- `load_motion_scene_images` decodes a folder under `<asset_id>#<index>`, bounded by
  `MAX_MOTION_SEQUENCE_PIXELS` (64 megapixels, AGGREGATE — bounding each frame separately
  would let a scene name 600 legal frames and exhaust memory one at a time).
- `MotionLibrary::prepare_scene_assets` stages a folder frame by frame into the generated
  directory it already uses for stills.
- Schema **7**; R11a; ADR 0026.

## Three defects found by running, not by reading

1. **The frame arithmetic was inverted.** The first version computed
   `time.num · rate.den / (time.den · rate.num)`, so `1/30 s` at 30 fps came out as frame 0
   instead of frame 1. The lane asserting a KNOWN index (`Some(2)` for `2/30 s`) is what
   caught it; an equality between two times would not have.
2. **The tail lane passed for the wrong reason.** Comparing `red_at(9)` with `red_at(3)`
   is satisfied by a lookup that always answers 0, because both become frame 0. The lane
   now asserts the known value (`24`, the fourth file's red channel) BEFORE the equality,
   and re-running the sabotage made it red.
3. **The bridge lane compared 33 ms with 0 ms.** At 30 fps, 33 ms is 0.99 frames, which
   floors to frame 0 — the two previews were the same picture and the lane failed on
   correct code. 40 ms is 1.2 frames, which is frame 1.

## Proven red, in the order the sabotages were run

| sabotage | what failed |
|---|---|
| the selector always answers frame 0 | `a_frame_index_reaches_the_instruction` (`Some(0)` vs `Some(2)`) and both renderer picture lanes |
| `index_at` always answers 0 | two `or_motion` lanes |
| the staging loop stages no frames | `frame 0 was staged` |
| the aggregate bound removed | `MOTION_SEQUENCE_TOO_LARGE` no longer returned |
| every frame FILE named frame 0 | three renderer lanes, including the picture comparison |

The empty-sequence rule is the sixth: it existed only after a sabotage of it stayed GREEN,
which is how the missing `count == 0` lane was found.

## The bound refused the product's own output

The aggregate pixel bound was written as 64 megapixels — a 4 096×4 096 picture, or about a
thousand 256×256 frames — and it was justified in a comment by exactly that reasoning. It
was wrong by arithmetic nobody did:

| the companions' own default | pixels |
|---|---|
| 90 frames at 1280×720 | 82.9 megapixels |
| the bound as shipped | 64 megapixels |

So a person could render an animation with the product's own helper and the product would
refuse to put it in a scene. No test noticed, because every fixture was small: the bound
lane wrote 400×400 frames and the picture lanes wrote 32×24 ones.

The bound is now 192 megapixels, chosen FROM the default rather than from a round number:
it admits 90 frames at 1280×720 with room for a 4K sequence of about 23 frames, and holds
8 640×4 800 pixels, which is the same ceiling `MAX_MOTION_CANVAS_PIXELS` puts on a scene's
own canvas. The decoded cost at the limit is 768 MiB of RGBA, which is the price of holding
an animation in memory and is why a bound exists at all.

The lane that holds this is stated as the CLAIM rather than as the number —
`the_companions_own_default_output_fits_the_bound` writes 90 × 1280 × 720 and compares it
against the constant, so raising the render default or lowering the bound fails it. Proven
red by putting the bound back to 64 megapixels.

## The doors a person actually walks

Two more doors were built after the first pass, and each found its own defect:

- **Import.** `MotionLibrary::import_sequence` copies a folder into the library so an
  asset does not depend on where the person's folder is. It asks the SCENE validator
  whether the count, rate and pattern are legal rather than repeating those rules — a
  second copy would be a second answer to "is this a sequence". Two defects came out of
  running it: an asset of kind `Image` is validated as one and needs an `image:` cover
  (`MOTION_ASSET_MISSING_PAYLOAD`), and the cover must MATCH the scene asset's path
  (`MOTION_ASSET_IMAGE_PATH_MISMATCH`) — true of a still, where the path IS the file, and
  false of a sequence, where the path names a folder and the cover is one frame inside it.
  The rule now admits a cover equal to `<path>/<first frame>` and refuses anything else.
- **The panel.** A sequence needs a folder, and the platform pickers this app has ask for
  FILES. Picking one frame and finding its siblings is one gesture that also states the
  naming pattern: `frame-0007.png` implies `frame-%04d.png` and the count on disk. The
  derivation is a top-level `siblingsOf` so a unit lane can test it without building a
  panel — and the widget lane then proves the panel CALLS it, which is the split that
  caught a sibling-count sabotage (`Expected: <3> / Actual: <1>`).

`scripts/smoke_motion_sequence.sh` drives the shipped CLI end to end: it writes three
frames, writes a scene BESIDE them naming them relatively (an absolute path is refused,
and the first run said so), then renders `0/1` and `2/30` through `or motion render` and
requires the two stills to differ.

## Two more defects, both in the counting

The panel's first derivation counted frames by calling `existsSync` in a loop until a file
was missing. Two things were wrong with that and only one was obvious:

1. **It cost one file-system call per frame**, up to 600 of them, on the UI isolate, inside
   a tap handler — a stall proportional to the length of the thing being imported.
2. **It answered one too few for a folder numbered from ONE**, which is exactly what
   `ffmpeg -i frame-%04d.png` writes by default: ten files numbered 1..10 counted as nine,
   and the tenth frame would have been silently dropped from the sequence.

A single directory listing fixes both, and it exposed a THIRD defect the counting bug had
been hiding: the scene model asks for `file_name(0)` first, so a one-based folder would
have failed to import at all. `MotionSequenceImport.first_index` now carries the number on
the first frame, and the import RENUMBERS onto zero — the model keeps one convention, the
tool keeps its own, and the conversion happens once at the door.

Both are proven red: the count sabotage reads `Expected: <3> / Actual: <0>`, and ignoring
`first_index` fails the import with `MissingImage("…/frame-0000.png")`.

## The frames that outlived the asset

Importing a sequence writes its frames to `sequences/<asset-id>/`. Removing the asset
deleted its catalog entry, its document and its preview — and left every frame, because the
cleanup path filtered candidates to `images/` and a directory is not a file anyway. The
`remove_file` on a directory failed with EISDIR and the error was swallowed by a `let _ =`,
so nothing anywhere said a leak had happened.

Two changes: the candidate filter admits `sequences/` as well as `images/`, and a path that
is a directory is removed as a TREE rather than as a file. The lane
`removing_an_imported_sequence_deletes_its_frames` asserts the folder is gone; **proven
red** by restoring the `images/`-only filter, which leaves
`…/sequences/827c355d-…` behind.

This is the second leak of the same family found this session — the first was 22 385
leftover fixture directories in `/tmp` — and both were invisible because the code that
failed was a `let _ =` on a filesystem call.

**A sabotage of the OTHER half stayed green, and that is worth recording rather than
hiding.** The cleanup rule has two halves: what an asset owns, and what the rest of the
catalog still names. I made both admit `sequences/` — and removing that from the second
half failed no lane, because each imported sequence owns `sequences/<its-own-id>/`, so a
removed asset's path can never equal a live asset's. The retention half is unreachable for
sequences BY CONSTRUCTION; it earns its keep for `images/`, which several assets can share.
The change stands (the two halves should agree, and a future folder-backed asset kind will
depend on it) but it is recorded as consistency rather than as a defect fixed, because a
green lane that cannot go red is the thing this project keeps warning itself about.

## A gap in the numbering is not the same as a count

Counting the contiguous run rather than the set exposed the third counting defect in the same
function: a folder holding frames **0, 1, 2 and 5** has four files and three frames. The
panel would have said `count: 4`, the import would have asked for `frame-0003.png`, and the
refusal would have reported a file the person could SEE in the folder as missing.

The count is now the length of the run that starts at the first index, and the panel refuses
a gapped folder by name before the import runs: "That folder holds 3 frames from 0, and 1
more that are not next to them. A sequence has to be numbered without gaps."

Proven red by counting the set again: `Expected: <3> / Actual: <4>`.

## What is still not claimed

- **No layer or keyframe import.** What a scene holds is a rendered sequence, not Rive's
  own object tree. Exposing layers would need the runtime's draw list inside the renderer,
  which is the in-process route ADR 0025 refused.
- **No interactive state machine.** A scene samples a fixed render; the companion contract
  already made that trade.
- The bounds are per-scene-file: `MAX_MOTION_SEQUENCE_FRAMES` is 600, so a 20-second
  animation at 30 fps fits and a longer one is refused rather than truncated.

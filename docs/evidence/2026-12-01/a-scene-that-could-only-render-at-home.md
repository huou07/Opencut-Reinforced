# A scene that could only render at home

**Date:** 2026-12-01
**Defect:** `motion asset instantiate` wrote a scene that could not render anywhere but the
library it came from.

## What happened

    or motion asset instantiate --library LIB --id ID --output out/shot.ormotion.json
    -> wrote out/shot.ormotion.json  (995 bytes)
    or motion render --file out/shot.ormotion.json --at 0/1 --output f0.png
    -> MOTION_IMAGE_MISSING_ASSET: the image is missing:
       /tmp/inst/sequences/<id>/frame-0000.png

The picture was in the library and the file it named was `sequences/<id>/frame-0000.png` —
a path relative to the SCENE. `instantiate` produced the scene and nothing else, so the
folder that path points at was never beside the scene.

It was not a sequence bug. A still instantiates into exactly the same refusal:

    -> MOTION_IMAGE_MISSING_ASSET: the image is missing:
       /tmp/st/images/<id>.png

So EVERY instantiated scene was unrenderable outside its library, which is the one thing an
"instantiate this asset as a scene I can render" verb exists to avoid.

## The fix

`MotionLibrary::prepare_scene_assets` already did exactly this — it copies a scene's pictures
beside the scene, rewrites the paths, and has a branch that stages a sequence's WHOLE folder
under `<index>/`. It was simply never called. `motion asset instantiate` now writes the
prepared scene rather than the raw one.

Verified by hand: after the fix, `out/0/frame-0000.png` and `frame-0001.png` appear beside the
scene and `motion render` draws DIFFERENT frames at `0/1` and `2/30`
(`8210eff992867d4804113548ed0f31ac` vs `f2033b0deac16e55d980b11573ceff44`).

## Two fixture lessons, both caught by running

1. **A file that only begins with the PNG signature imports and does not render.** The import
   door checks the signature alone, so `b"\x89PNG\r\n\x1a\n" + three bytes` passes it; the
   renderer decodes, answers `MOTION_IMAGE_INVALID_PNG`. The lane now uses
   `or_render::encode_png`, which is the same encoder the product ships.
2. The first version of the lane asserted only that the scene file existed. That is the claim
   the defect SATISFIED — a well-formed scene naming pictures that are not there. The lane now
   asserts the staged folder AND that a render reaches it.

## The lane

`an_instantiated_scene_carries_the_pictures_it_names` — stages two real frames, instantiates,
requires `0/frame-0000.png` and `0/frame-0001.png` beside the scene, then renders. **Proven
red** by not calling `prepare_scene_assets`: `the first frame was staged beside the scene`.

## What this does NOT claim

- `instantiate` writes `<index>` folders beside the scene rather than a single self-contained
  file. That is `prepare_scene_assets`' own convention, shared with `motion publish`, and it
  is what makes the scene portable; a single-file container is a different feature.

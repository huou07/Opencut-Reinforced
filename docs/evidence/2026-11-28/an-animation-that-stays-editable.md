# An animation that stays editable

Date: 2026-11-28

## What was there

Lottie was in the product as a sidecar. `or tools` detected a `puppeteer-lottie`
install, and `scripts/lottie-render/render.js` drove a headless browser to turn the
JSON into frames. The capability matrix recorded the residual honestly:

> Lottie/dotLottie playback — PARTIAL — "runtime support in media | not as a live
> editable layer"

A rendered Lottie is a video. A person can trim it and grade it and cannot change
one word of the animation, which is the thing they downloaded a Lottie to do.

Two pieces of machinery already existed, from the SVG import (ADR 0017, schema 5):
`MotionNodeKind::Path` with typed segments, and the rule that what a document asks
for and a scene cannot draw is REPORTED and never approximated. The missing piece
was temporal: a Lottie stores its ease per SEGMENT, so a track-level curve cannot
express an animation that mixes an ease-out entrance with a linear hold — added
first, as schema version 6 (ADR 0019, commit `70ba8066`).

## What was built

`crates/or_motion/src/lottie.rs` (new, ~2180 lines with its lanes), one CLI verb,
one panel route, and one container reader.

- `scene_from_lottie(bytes, name, duration_milliseconds)` reads the document into a
  `MotionScene`. A shape layer (`ty 4`) becomes typed nodes; `ty 3` (null) is walked
  for its transform only; every other layer type is dropped by name.
- Layers are walked in REVERSE. Lottie draws its first layer on top, a scene paints
  in document order, and getting this backwards silently puts the background over
  the foreground.
- Transform order is Lottie's: `translate(p) · rotate(r) · scale(s) · translate(-a)`,
  which is why the anchor composes on the RIGHT. An affine is carried through the
  layer chain and applied to geometry, so a rotated group's shapes land where the
  document puts them.
- Animated `p`/`r`/`s`/`o` become tracks. Translation is written as a DELTA from the
  static position (a scene adds translation to a node's position), rotation as a
  delta from zero, scale as `value / 100` because Lottie stores a percentage, and
  opacity as `value / 100`.
- A keyframe's `o` handle is the segment's FIRST control point and `i` the second —
  `[ox, oy, ix, iy]` — and `h: 1` becomes `MotionEasing::Hold`, a step, because a
  fast curve would still draw motion the author did not ask for.
- `animation_from_container` reads a `.lottie`: the end-of-directory record, one
  central header per member, then the named `animations/*.json` (the manifest's id
  when it names one, the first animation otherwise). Deflated members are inflated
  with `flate2`, which was already in the lock file through `png`, so the tree gained
  no second decompressor. `dotlottie-rs` was NOT added: it is a player and drags
  `thorvg` with it, which would be a second rasteriser in a product that has one.
- `or motion from-lottie --source PATH --output PATH.ormotion.json`, and
  `motion_scene_read` in the bridge: a `.lottie`, or a `.json` that carries `layers`
  without a scene's own `format` marker, opens through the same entry point a scene
  and a `.svg` already used.

Bounds, all structural: 16 MiB document, 64 MiB unpacked animation (refused from the
header before the body is read, so a zip bomb costs one header read), 512 container
members, an 8192 px canvas edge with the geometry scaled alongside the clamp.

## Five defects the lanes found

Each was found by a lane going red, and each was fixed at its owner rather than at
the assertion:

1. Layer dispatch treated `ty 4`, the one type a shape document uses, as unknown and
   refused every real file.
2. Easing handles were read with `as_f64()`, but After Effects writes ARRAYS —
   `"o": {"x": [0.6], "y": [0]}` — so every curve was silently lost. Fixed with a
   `scalar` helper that accepts a number or the first element of an array.
3. Keyframe times stayed FRAME NUMBERS while everything downstream is milliseconds,
   so a 90-frame animation's last key landed at 90 ms. Fixed by converting once, in
   `prop_key`, through `Timing::milliseconds`.
4. An animated property's first keyframe was baked into the placement map AND
   replayed as a track, applying it twice: the badge's 70 % scale arrived at 49 %.
   Fixed by leaving an animated property at its NEUTRAL value in placement and
   letting the track carry the whole motion.
5. Every track sampled the UNION of all animated properties' times, inserting
   midpoints the author never wrote. Fixed: each property uses its own `times()`.

## What the lanes prove

`crates/or_motion/src/lottie.rs` (14 lanes): the badge imports as one rectangle at
220×220, corner radius 28, fill `(23,23,28)`, at `(210,70)` on a 640×360 canvas; its
rotation track runs 0→90° carrying the document's own `[0.6, 0.0, 0.4, 1.0]`; the
scale track is a multiplier 0.7→1.0→0.7 and the two ends DRAW DIFFERENTLY; a hold
stays a step; a gradient and a trim path are named rather than invented; a file that
is not a Lottie is refused with `MOTION_LOTTIE_UNREADABLE`; an oversized document is
refused before parsing; the same bytes give the same scene id.

The container lanes matter as much: a stored container and a DEFLATED one both open,
and the container's scene is asserted EQUAL to the plain document's scene — the
container is a wrapper, not a second format. A container with no animation says so, a
file that is not a zip is refused by its own door, and a TRUNCATED container is
refused rather than walked off the end of the buffer.

`crates/or_cli/tests/semantic_cli.rs` (4 lanes, through the real binary): the verb
writes a scene whose node is a rectangle of the document's own size and whose second
keyframe is at `3/2` s — the document keyed at frame 45 of 30 fps; a gradient beside
a solid shape is reported while the solid survives; a document with no layers is
refused with the code; `--duration-ms 0` is refused as usage. The written scene is
then handed to `or motion validate` and passes, so this verb cannot produce a file
no other command will read.

`crates/or_app_bridge/src/api/motion_library.rs` (2 lanes): the same badge opens in
the panel's reader with its nodes and its rotation track, and a `.lottie` container
opens to the same 640×360 scene.

`apps/or_app/test/widget_test.dart`: the panel's open control asks the labelled
dialog for every extension it can open — `json`, `svg` and now `lottie` — instead of
the multi-select media panel.

## What is not built

No scene-to-Lottie export, and this increment does not imply one: a scene has no
precomposition, matte or trim path, so the round trip would lose exactly the things
nobody is told about. The import is a snapshot of the values, not a link to the file:
editing the `.json` afterwards does not change the scene. The importer's structural
limits are recorded rather than hidden — an animated transform must be the only
animated transform on a shape's chain, and rotation/scale is exact only when the
shape's centre sits on the layer anchor, because a scene turns a node about its own
centre while a Lottie turns a layer about its anchor.

# 0020 — A Lottie becomes a scene, not a rendered video

Status: Implemented (2026-11-28)

Date: 2026-11-28

## Context

Lottie has been in the product for a while as a *sidecar*: `or tools` detects a
`puppeteer-lottie` install and the renderer runs `scripts/lottie-render/render.js`,
which drives a headless browser to turn the JSON into frames. That path works and
stays.

It is not the same product as an editable layer. A rendered Lottie is a video: a
person can trim it and grade it, and cannot change one word of the animation. The
capability matrix recorded exactly this, as the residual on the row:

> Lottie/dotLottie playback — PARTIAL — "runtime support in media | not as a live
> editable layer"

ADR 0017 had already established the machinery an editable import needs: a typed
`path` node, absolute scene geometry, and a hard rule that what a document asks for
and a scene cannot draw is *reported*, never approximated. ADR 0019 then added the
one thing Lottie needs that a track-level easing cannot express — a cubic Bézier
curve per SEGMENT, stored on the keyframe that starts it.

The technology review's earlier note said Rive is out of scope ("native playback
would need the C++ runtime") and that the adoptable piece of the Lottie ecosystem
is "the MIT Rust `dotlottie-rs` core if Lottie import ever becomes scope". That
note is worth reading precisely: `dotlottie-rs` is the *player*, and it carries a
rasteriser (`thorvg`) that would be a second renderer in a product that already has
one (`or_render::motion`). Nothing here needs a player. What an editable import
needs is a *reader*.

## Decision

- **A Lottie document is READ, not played.** `or_motion::lottie::scene_from_lottie`
  turns the JSON into `MotionScene` values: shape layers become typed nodes
  (`rectangle`, `ellipse`, `path`), transforms become `TranslationX`/`TranslationY`/
  `Rotation`/`Scale`/`Opacity` tracks, and a keyframe's `o`/`i` handles become the
  segment's curve under schema version 6.
- **The renderer stays the one the product has.** The result is drawn by
  `or_render::motion` like every other scene, so a Lottie preview and a Lottie
  export are the same code path as a title card's, and an imported animation can be
  mixed with authored nodes in one scene.
- **`dotlottie-rs` is not added.** It is a player and it drags `thorvg` with it. The
  only piece of dotLottie this needs is its *container*: a zip whose animation is a
  JSON member. That is read with `flate2`, which is already in the lock file
  (`png` pulls it), so the tree gains no second decompressor and no second renderer.
- **The container is opened through the same door as the document.**
  `scene_from_lottie` accepts `.json` and `.lottie` bytes alike, and
  `animation_from_container` is the only place a zip is parsed. A caller never has
  to know which of the two it is holding; the panel's one "open" control and the one
  CLI verb both work on either.
- **A layer type a scene cannot express is dropped and NAMED, once.** A gradient
  fill, a trim path, a repeater, a mask, a precomposition, a text layer, an image
  layer, a layer effect: each is a sentence in the answer with the layer's own name
  where the document gives one, because "your animation lost its shading" is a
  thing a person has to learn before they trust the import. A document where
  EVERYTHING is dropped is refused with those reasons rather than imported empty.
- **Bounds are structural, not advisory.** 16 MiB of document before parsing, 64 MiB
  of animation inside a container (checked from the header before the body is read,
  so a zip bomb costs one header read), 512 container members, an 8192 px canvas
  edge with the geometry scaled alongside the clamp, and the scene's own keyframe
  bound per property.

## Rejected alternatives

- **Embed `dotlottie-rs` and play the file.** Refused: a player is a rasteriser plus
  a timeline, and this product has both. It would also make a Lottie a video again —
  the exact residual the row records.
- **Keep using the sidecar for the picture and separately import the JSON.** Refused:
  two answers to "what does this animation look like" that can disagree, with the
  disagreement invisible until export.
- **Approximate what is dropped** (a gradient fill becomes its first stop, a trim
  path becomes the whole path). Refused for the reason ADR 0017 gives: a document
  that quietly loses its shading is worse than one that says what it left behind.
- **Flatten easing per track** instead of schema version 6. Refused in ADR 0019,
  before this importer existed, because a real animation mixes curves within one
  property.
- **Bake the first keyframe value into the node's placement** and also write it as a
  track. Refused: it applies the same value twice (a 70 % scale became 49 % while
  this was being built), and the fix that keeps both surfaces honest is to leave an
  animated property at its NEUTRAL value in placement and let the track carry the
  motion.

## Consequences

- The matrix row moves from "runtime support in media" to an editable layer; the
  sidecar stays for the case where a person genuinely wants the Lottie's own
  rasteriser.
- The import direction is one-way. There is no scene-to-Lottie export, and this
  record does not imply one: a scene has no notion of a precomposition, a matte or a
  trim path, so the round trip would be lossy in the direction nobody can report.
- What is imported is a *snapshot of the values*, not a link to the file: editing
  the `.json` afterwards does not change the scene. That is deliberate (a scene is
  the document, and the composition-link row is the machinery for "this was rendered
  from something that moved"), and it is stated in the spec's non-goals rather than
  left for a person to discover.
- The importer's limits are load-bearing: an animated transform must be the only
  animated transform on a shape's chain, and rotation/scale is exact only when the
  shape's centre sits on the layer anchor. Both are in the module documentation
  because a scene turns a node about its own centre and a Lottie turns a layer about
  its anchor, and pretending otherwise would silently move geometry.

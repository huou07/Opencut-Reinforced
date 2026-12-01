# A Rive in a scene is a frame sequence, not a player

**Status:** Accepted (2026-12-01)

## Context

The Rive row's last named gap is "no Rive node in the MotionScene". A `.riv` reaches a
project today as a rendered file the companion wrote — the agreement every companion makes
— and that file is a clip on the timeline. Putting Rive content INTO a scene is a
different question: a scene is a document of typed nodes that rasterises on the CPU, and a
scene node that draws a Rive artboard "at a time" is what a person would expect.

Two routes exist and only one of them is open:

- **Link the runtime into the renderer.** `or_render` would call `rive::File::import` and
  draw an artboard at a scene time. This is a second renderer inside the process that
  already has one, it puts `librive.a` (or a C++ shim) on every build of `or_render`, and
  it makes "OR starts and edits video with no Rive installed" false. ADR 0025 already
  refused this for the companion, and the owner's condition 2 is the same condition here.
- **Sample a frame sequence.** The companion already writes numbered PNG frames. A scene
  asset that names a FOLDER of frames plus a rate, and a node that draws the frame whose
  index the scene time selects, needs no runtime at all: it is the image path this
  renderer already has, with the picture varying over time.

## Decision

A Rive in a scene is a **frame sequence asset**, not a player.

`MotionAsset` gains one optional field:

```rust
pub struct MotionAsset {
    pub asset_id: String,
    pub sha256: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<MotionAssetFrames>,
}

pub struct MotionAssetFrames {
    pub count: u32,
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// `frame-%04d.png` and friends; exactly one `%0Nd` conversion, because anything
    /// richer is a pattern language nobody needs to learn to render a folder.
    pub pattern: String,
}
```

An `Image` node whose asset carries `frames` draws the frame at the scene time, and the
resolution happens in ONE place: `resolve_node` puts the index on the instruction, so the
rasteriser stays a function of the instruction and nothing else.

Schema version 7. A version 6 scene parses unchanged and a scene with no sequence asset
writes no new key.

## Why not a new node kind

`MotionNodeKind` is the set of things a person can DRAW. A frame sequence draws a picture —
exactly what `Image` is — and the only new fact is WHICH picture. A `Rive` kind would have
said the node's meaning depends on which tool produced the folder, which is a fact about
provenance rather than about drawing; it would also have made every future "frames from
some other tool" case a new kind.

## The bounds, and what a missing frame does

- `MAX_MOTION_SEQUENCE_FRAMES = 600` (twenty seconds at 30 fps). A longer sequence is not
  refused because it is unreasonable to want; it is refused because a scene file that
  names six thousand pictures is a scene that cannot be opened on a machine that has them
  as stills.
- A frame index past the end CLAMPS to the last frame. A scene may be longer than the
  animation it embeds, and holding the last picture is what every editor does; drawing
  nothing would make the tail of a scene silently empty.
- A missing frame file draws the same visible placeholder a missing still does, so a gap is
  a diagnostic rather than a hole.
- Loading is lazy per frame: only the frames the render touches are decoded, so a 600-frame
  sequence costs what its visible frames cost, not what all of them would.

## Consequences

- The companion's output becomes usable inside a scene without a second renderer, and the
  same asset shape would carry frames from any tool.
- A scene cannot drive a state machine interactively — it samples a fixed render. That is
  the trade the companion contract already made, and it is recorded here rather than
  discovered later.
- Version 7 is additive: nothing that parsed at 6 stops parsing.

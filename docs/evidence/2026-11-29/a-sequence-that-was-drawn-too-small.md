# A sequence that was drawn too small

Date: 2026-11-29

## The defect

`nested_canvas_size` decides how big a compound clip's sequence is rendered before it is
composited into the frame:

```rust
let (width, height) = nested
    .canvas
    .map_or((MAX_BLANK_WIDTH, MAX_BLANK_HEIGHT), preview_canvas_size);
```

`MAX_BLANK_WIDTH`/`MAX_BLANK_HEIGHT` are 640×360. They exist for one purpose: the size of an
**empty** preview, so there is something to show when there is nothing to show.

A sequence with no canvas is not empty. It is a sequence whose canvas a person cleared — the
canvas control allows exactly that — and whose clips are perfectly real. Such a sequence was
rendered at 640×360 and then composited as a layer into a 1920×1080 frame, which upscales it.
The softness is baked in before the grade, the effects or the encoder ever see it.

## Why no lane saw it

Every fixture either set a canvas or drew a blank sequence:

- `inner_program` sets `canvas: Some(SequenceCanvas::new(WIDTH, HEIGHT))`;
- the compound lanes use it;
- the "sequence longer than its clip" lane draws the background, where size is irrelevant.

So the fallback was exercised only in the case where it is correct.

## The fix

A sequence with no canvas is now measured by the biggest video clip it holds — the same rule
the root timeline uses when a project sets no canvas, so the two levels answer "how big is
this" the same way. `MAX_BLANK_*` still stands for a sequence of titles, which has no video
clip to measure and is exactly the case the constant was written for.

The caller's frame remains a ceiling: an export asking for 640×360 still gets 640×360.

## The lane

`a_sequence_with_no_canvas_is_drawn_at_the_size_of_its_biggest_clip` asserts three things,
and each rules out a different wrong answer:

| claim | rules out |
|---|---|
| 1280×720 in, 1280×720 out | the blank fallback |
| an export bound of 640×360 still wins | ignoring the caller's frame |
| a title-only sequence answers 640×360 | removing the fallback instead of narrowing it |

**Proven red** by restoring the old fallback: `left: (640, 360)` against `right: (1280, 720)`.

One fixture lesson: `inner_program` draws a TEXT clip, so `nested.video_clips[0]` does not
exist and the first version of the lane panicked on its own fixture rather than on the
product. The lane now pushes a real video clip through the same builder the blend lanes use.

## What this does NOT claim

- **Not that the blank size is wrong.** It is right for an empty preview and for a sequence of
  titles.
- **Not that scaling a layer is avoidable.** A compound clip is a layer and may legitimately be
  larger or smaller than the frame; the compositor's shader handles that. The defect was being
  smaller than the content, not being smaller than the frame.

# A clip that stated no size, and the accident that protected it

Date: 2026-11-29

## Two facts that were each fine on their own

**A compound clip stated no dimensions.** `add_clip` built its `VideoClip` with
`source_dimensions: None`, which reads correctly: a compound clip has no *source* to measure.
Its picture comes from the compositor.

**A sequence with no canvas is measured by its content.** `natural_nested_size` answers "how
big is this" from the biggest video clip the sequence holds, so a sequence that states no
canvas is drawn at the size of what it contains rather than at a blank 640×360. That was
commit `74392b27`, written for a real defect: a 1080p inner clip rendered at 640×360 and
upscaled as a layer.

## Together

A sequence whose only clip is another **compound** had nothing measurable at all — every clip
in it stated `None` — so it fell back to the blank 640×360 and downscaled a 1080p picture *two
levels deep*, which is exactly the case nesting exists for.

The fix is one field: a compound clip states the size of the sequence it draws, which is a
fact the sequence holds. The lane asserts it on the programme `add_clip` built rather than on a
hand-made fixture, because a fixture would carry whatever the lane put there. **Proven red**
by restoring `None`: `left: None`, `right: Some((320, 180))`.

## The accident this broke

Setting the dimensions immediately failed a different, older lane:

```
the export frame renders: PreviewError { code: "EXPORT_MEDIA_DECODE_FAILED",
  message: "the media source file does not exist" }
```

`direct_video_clip_at` is a compositor shortcut: when one video clip covers the output at
identity transform and the right size, its decoded frames go straight to the encoder. It
checked the size and never checked whether the clip had a **source**. A compound clip never
qualified, but only because it stated no dimensions — the size test excluded it.

So the shortcut was right *by accident*, and the size fix removed the accident. Both
shortcuts (`direct_video_clip_at` and the NV12 `clip_covers_output` fallback) now exclude a
drawn clip explicitly.

**The lesson, which is the reason this page exists:** a predicate that is correct for the
wrong reason is not correct. It is a predicate that will fail on the day the reason goes away,
and nothing in the test suite said which reason each clause was holding up. The size test was
doing two jobs — "is this the right size" and "does this have a source" — and nobody knew the
second one was being done at all.

## What this does NOT claim

- **Not that every shortcut is now audited.** These two were found because a lane went red.
- **Not that a compound clip is a normal video clip.** It carries a placeholder source that
  the decoder must never be asked about, which is why the exclusion is explicit rather than a
  size that happens to be wrong.

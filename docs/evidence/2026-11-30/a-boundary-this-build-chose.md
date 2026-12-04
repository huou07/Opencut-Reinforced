# A boundary this build chose

Date: 2026-11-30
Host: Debian 13.

## The sentence that had to stop being true

Rows 233 and 234 both ended with the same clause, in different words:

> *no FRAME-level reuse for the encoded profiles (an MP4 is one inter-frame stream, so taking part
> of one means re-muxing across a **keyframe boundary this build did not choose**)*

The parenthetical was the real obstacle. Not "splicing is hard" — splicing is arithmetic — but that
**the build did not know where the boundaries were**, because nothing set a GOP. libvpx and libx264
each picked their own interval, so any partial-reuse design would have had to discover the boundary
after encoding and hope it stayed put.

## What changed

`crates/or_media/src/encoder.rs` now sets `g` on both the VP9 and the H.264 paths, from one rule:

```
KEYFRAME_INTERVAL_SECONDS = 1.0
keyframe_interval_frames(numerator, denominator)
  = round(numerator * 1.0 / denominator), clamped to 1..=600
```

The clamps are not tidiness. **A GOP of zero means "the encoder chooses"** to both libraries, so the
floor of one frame is the difference between a file this build can describe and one it cannot. The
cap of 600 keeps a pathological rate from asking for an unbounded interval.

One second rather than a longer one is a **product** decision, not a picture-quality one: it bounds
how much of an interrupted or partly reusable export has to be re-encoded. A longer interval makes a
cleaner file and a more expensive interruption.

## Verified on a real file, not on a flag

A claim about `options.set("g", …)` is a claim about an argument. The claim that matters is about
the file, so it was opened:

```
$ or export start --profile webm --quality speed   # 320x180, 30 fps, 90 frames
$ ffprobe -show_entries frame=key_frame -of csv … | awk
frames=90 keyframes=3
frames at 0, 30, 60
```

**One second apart, exactly, at the delivery's own rate.** Before the change the same project
produced **1 keyframe in 90 frames** — the encoder's own choice, which is precisely what no reuse
plan could cite.

A subtlety worth recording: the first attempt at this measurement read **1 keyframe** and looked
like a failure. The `or` binary predated the encoder change. Rebuilding the CLI turned the same
project into 3. A measurement taken with a stale binary is a measurement of the previous build.

## What this makes possible, and what it does not do

With a named interval, "the frames before the boundary" and "the frames after it" are addressable,
which is the precondition both rows' notes were asking for. It does **not** implement frame-level
reuse: that still means re-muxing, re-timing and re-verifying a stream against the encoder's own
output, and neither row claims it yet.

## The lanes

`crates/or_media/src/encoder.rs::keyframe_interval_tests`:

- `an_interval_is_one_second_of_frames` — 24/30/60 at integer rates, 29.97 (30 000/1001 → 30) and
  23.976 (24 000/1001 → 24), because a rate that is not an integer is the case a `*rate` expression
  gets wrong.
- `an_interval_is_never_zero_and_never_unbounded` — a zero numerator, a zero denominator, a rate so
  low one second is under half a frame (still one frame), and 100 000 fps (capped at 600).

Rust **2289 passed / 0 failed**; clippy 0.

## The record, so the fact travels with the file

A keyframe interval the build sets is only useful if a reader can discover it later, and a reader
holding an `.mp4` cannot ask which build wrote it. `DeliveryRecord` gained
`keyframe_interval_frames: u32`, filled from **the same function the encoder is given**, so the two
cannot disagree:

```json
{
  "schema_version": 1,
  "profile": "webm_vp9_opus",
  "quality": "speed",
  "encoder": "libvpx-vp9",
  "frame_rate_numerator": 30,
  "frame_rate_denominator": 1,
  "keyframe_interval_frames": 30,
  "content_digest": "f09296a9…",
  "bytes": 8064
}
```

That is a real export, and its file carries keyframes at frames 0, 30 and 60 — the record says 30 and
the file agrees.

### The field is `#[serde(default)]`, and the default matters more than the field

Every delivery written before today reads back as **0**. That value MUST mean *not recorded*, never
*no keyframes*:

- a reader that treated 0 as "this file has no boundaries" would **refuse to reuse** a file that has
  plenty — a lost optimisation dressed as caution;
- a reader that treats it as "unknown" falls back to the old whole-file behaviour, which is correct
  and merely no better.

The lane `a_record_written_before_the_field_existed_reads_as_unknown` pins that sentence, because the
distinction is the whole reason the field defaults rather than being required.

# What frame reuse would save

Date: 2026-11-30
Host: Debian 13, Intel UHD 770.

## The question rows 233 and 234 kept deferring

Both rows said frame-level reuse needs *"an encoder that can APPEND from a chosen boundary into a
partly-written stream"*, and the previous page proved that no shortcut exists: the shipped FFmpeg has
no `concat` demuxer.

But there is a second reading of "reuse" that needs no muxer at all, and neither row had priced it:
**decode the old delivery's frames and re-encode them**, skipping the RENDER. That is what the PNG
sequence path already does (`reuse_video_frame` reads a PNG rather than re-rendering), and the same
question applies to an encoded profile.

## Measured, three numbers

| Stage | Cost | Source |
|---|---|---|
| render one 1080p frame (submission + readback) | **1.893 ms** | `render-frame-time` budget row, p50 over 60 frames |
| decode one frame of an encoded delivery | **0.722 ms** | `OR_DECODE_THROUGHPUT frames=90 elapsed_ms=65 fps=1365.7` |
| encode one frame (H.264, this host) | **5.102 ms** | `export-throughput` budget row, 196 frames/s |

## The arithmetic that follows

```
full render + encode        1.893 + 5.102 = 6.995 ms per frame
decode + encode (reused)    0.722 + 5.102 = 5.824 ms per frame
saving per reused frame     1.171 ms — 16.7 % of the frame
a 900-frame export          ~1.05 s
```

**The encode dominates and cannot be skipped.** A reused frame still has to be encoded: the encoder
is a serial state machine that consumes frames in order (`FfmpegExportWriter::write_video_frame`),
and an inter-frame stream has no way to carry a frame it was not given.

So frame reuse for an encoded profile buys **16.7 %**, against a PNG sequence where it buys the whole
render. That is why the PNG path has it and the encoded path does not: the same feature, worth a
quarter as much, for the same amount of new code.

## What this does and does not decide

It does **not** say the work is worthless. On a long export a second saved is a second, and a
project where one title changed has 95 % reusable frames.

It **does** say the work's value is bounded by the encode, and that any plan which assumed
"reuse the frames and the export is nearly free" was over-optimistic by a factor of six. The next
person to pick this up should start from 16.7 %, not from "almost all of it".

## What is NOT claimed

- The decode number is for a 1080p fixture at 90 frames with the decoder's own session; a longer
  stream behaves differently as the decoder fills its queue.
- The encode number is the export budget's own measurement on this host, not a claim about any other.
- Nobody has implemented it. This page prices the work so the decision is made with the number
  rather than with the phrase "it would obviously be faster".

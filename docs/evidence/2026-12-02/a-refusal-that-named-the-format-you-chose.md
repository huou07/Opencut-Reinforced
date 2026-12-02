# A refusal that named the format you had already chosen

**Date:** 2026-12-02
**Defect:** every non-FFV1 export that failed to open its encoder answered with a sentence
hard-coded to MP4 — including a WebM export, which was told to switch to WebM.

## How it surfaced

I was asking whether `--short-side` had an upper bound. `20000` produced:

    MP4 could not be encoded here: the libvpx-vp9 encoder did not open (Invalid argument).
    … Export WebM or Matroska instead if the file matters more than the format.

The request was `--profile webm`. **The sentence told a person to choose what they had chosen.**
The encoder name in the same sentence — `libvpx-vp9` — says WebM plainly, so the message contradicted
itself in one line.

## Why it reached everything

`h264_open_error` was one function, written for MP4, and called from the single
`open_as_with(...)` site that every non-FFV1 profile goes through:

    video_context.open_as_with(video_codec, options)
        .map_err(|error| h264_open_error(video_codec.name(), error))

So the sentence was not "wrong for an edge case"; it was the answer for **two of the three profiles**,
and the third (lossless Matroska) does not go through that site.

## Fixed

`FfmpegExportProfile::container_name()` names what each profile writes, and the refusal takes it:

    "{container} could not be encoded here: the {encoder} encoder did not open …"

The remedy sentence also lost its format-specific advice — "Export WebM or Matroska instead" is only
sensible when the failing format IS MP4 — and now says `Choose a smaller delivery size, or another
format, if the file matters more than the shape.` That names the thing I had actually done wrong in
the test (a 20 000-pixel short side) as well as the format escape.

Measured after, on the same request: **`WebM could not be encoded here: the libvpx-vp9 encoder did not
open …`**

## The lane, and a measurement trap on the way

`every_profile_names_its_own_container` asserts each name AND that the three are DISTINCT — a
copy-paste duplicate would satisfy a per-profile assertion while still naming the wrong container for
one of them. **Proven red** by pointing `WebmVp9Opus` at `"MP4"`: `left: "MP4" / right: "WebM"`.

**The trap:** after rebuilding, the same request STILL answered "MP4". The binary was current; the
**session server** answering it had been started before the rebuild and was running the old code. A
detached server holds the old build for as long as it lives, and every `export start` goes through it.
Restarting the session produced the fixed sentence immediately.

This host has produced that class of confusion before — a bench row measured a binary older than the
source, and a `flutter test` timeout fired across a machine suspend. **A measurement is a measurement
of a process, and the process may not be the one you just built.**

## What this does NOT claim

- That the two remaining `EXPORT_*` refusals name their format. I fixed the encoder-open sentence, not
  an audit of every export refusal.
- Anything about the 8K wall itself. `--short-side 7680` fails on both VP9 and H.264 on this host, and
  `4320` succeeds; the real ceiling here is the runtime's byte budget, whose refusal arrives as
  `EXPORT_MEDIA_DECODE_FAILED: runtime media budget exceeded (limit 268435456, request 56428200)` — a
  request that FITS the stated limit, refused with a code that says "decode". That is a separate
  defect and is NOT fixed here.

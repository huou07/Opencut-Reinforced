# A container guessed from a file name

**Date:** 2026-12-03

## What the full matrix found

`packet_splice`, in the **Linux native build** job:

```
a_copied_prefix_is_the_same_frames_the_source_held  FAILED
  the copied file holds frames, not just a header
a_writer_that_copied_a_prefix_and_encoded_the_rest_matches_a_straight_export  FAILED
```

The copy produced a **zero-byte** file while every capability check said WebM was
available. That combination is the clue: `describe_export_capability().webm_available` asks
whether `libvpx-vp9` and `libopus` exist, and they do — the ENCODERS are there. The MUXER
is a separate question, and this build enables `matroska,mov,mp4` for its libraries and
`webm` only for its packaged desktop helpers.

`copy_packets_until` opened its destination with

```rust
format::output(destination)
```

which asks FFmpeg to guess the muxer from the file's **extension**. `.webm` names a muxer
this build does not carry, so the guess failed inside a call whose error was not the one
being asserted on, and the lane correctly said the file holds no frames.

## The fix

`format::output_as(destination, container)` with the container passed IN by the caller —
`copy_packets_until(source, destination, container, cut_frames)`. The caller is the writer
that produced the source, and it knows which profile wrote it; a file name is a hint.

## Why this could not be found here

This host links the desktop bundle, which enables `webm`. The Linux CI job builds the
LIBRARY set, which does not. Both are correct about their own FFmpeg.

The general statement: **`webm_available` is a claim about encoders and says nothing about
muxers.** Nothing in the product asks whether a muxer exists, so a gap between the two
lists appears as an empty file rather than as a refusal. That gap has now produced two
failures in two days (the WAV muxer in the link build, this one).

## Not claimed

- No `can_write(container)` predicate was added. It is the obvious next step and it is a
  behaviour change — a build without a muxer would start REFUSING a profile it can encode
  — so it is recorded here rather than slipped into a fix commit.
- The three native builds were skipped on the pull request until this change enabled them
  through `OR_VERIFY_DESKTOP_ON_PULL_REQUEST`. Every real failure on this branch came from
  one of them.

# `rawvideo` is a muxer

**Date:** 2026-12-03

## Three rounds, one cause

`packet_splice` failed in the **Linux native build** on three consecutive pushes. Each round
produced the same sentence:

```
the copied file holds frames, not just a header
```

Round one I blamed the muxer for the copy and made it explicit (`output_as` with the
container passed in). Round two I blamed the time base and rebased timestamps before
rescaling. Both of those were real defects — the first is why the same job had also failed
on Windows — and neither was THIS one.

Round three added a diagnostic that captured ffmpeg's stderr and its exit status, and the
answer arrived immediately:

```
reading …/source.webm with "ffmpeg" wrote 0 bytes and exited exit status: 234;
ffmpeg said: [AVFormatContext @ …] Requested output format 'rawvideo' is not known.
```

The helper could not ENCODE `rawvideo`. The lane was fine, the copy was fine, the source was
fine; the chain was "read frames to compare" and the build had `--enable-muxer=image2
--enable-muxer=image2pipe --enable-muxer=wav` and no `rawvideo`.

`rawvideo` is a **muxer** — a raw stream is what you `-f rawvideo -` into — and this build
list was written for the helpers a PERSON needs (waveform pictures, WAV stems, PNG stills).
No user-facing verb writes a raw frame; a test does.

## The fix, in two halves

`--enable-muxer=rawvideo` and `--enable-encoder=rawvideo` in `FFMPEG_HELPER_CONFIGURE_ARGS`,
in BOTH workflows that define it — `check-repo.sh` asserts the two copies are identical, and
it caught me adding the first half to only one.

**The muxer was half of it, and the next CI run said so in one line:**

```
Automatic encoder selection failed: Default encoder for format rawvideo (codec rawvideo) is
probably disabled. Please choose an encoder manually.
```

A raw stream needs BOTH, and the two names differ only in the flag: `--enable-muxer=rawvideo`
lets ffmpeg write the container, `--enable-encoder=rawvideo` lets it produce the frames. Under
`--disable-everything` neither is implied by the other.

That second message is the diagnostic working: it named the missing ENCODER, not the file, so
the next edit was one line. The first two rounds had no such sentence to read.

**A YAML trap worth recording:** the first version put the explanation INSIDE the folded
scalar (`>-`), where `#` is a WORD rather than the start of a comment. The generated
configure line then contained six comment fragments as arguments. The comment now sits above
the key, and `python3 scripts/ffmpeg_configure_args.py` prints the line for inspection.

## What would have found it in round one

The diagnostic, in any form. `frames()` swallowed the child's stderr and ignored its exit
status, so a decoder refusal and an empty file were the same observation. It now reads both
and names the binary, the byte count, the status and what ffmpeg said.

The general statement: **a helper that discards a child's stderr turns every failure into
"nothing happened".** Four lanes in this file shared one such helper.

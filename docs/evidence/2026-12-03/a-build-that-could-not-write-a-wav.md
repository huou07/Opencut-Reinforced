# A build that could not write a WAV

**Date:** 2026-12-03

## What CI said

`Rust checks`, four lanes in `crates/or_media/tests/wav_stem_export.rs`:

```
thread 'a_stem_carries_exactly_the_samples_it_was_given' panicked at …:84:
  the writer opens: ExportEncodeError("Invalid argument")
thread 'the_stem_is_48k_stereo_16_bit'                  …:152:56
thread 'an_empty_stem_is_an_empty_but_valid_wav'        …:133:52
thread 'the_file_does_not_depend_on_how_the_caller_chunked' …:111:57
test result: FAILED. 0 passed; 4 failed
```

"Invalid argument" is ffmpeg-the-third's `AVERROR(EINVAL)`, i.e. the container could not be
created. It names nothing, which is why this took a configuration read rather than a code
read.

## The cause

The Rust job compiles its own FFmpeg from `FFMPEG_COMMON_CONFIGURE_ARGS`, which is the
minimal LIBRARY build:

```
--disable-everything
--enable-demuxer=matroska,mov,wav,mp3,ogg,flac,aiff,avi,image2,image2pipe,png_pipe,jpeg_pipe,webp_pipe
--enable-muxer=matroska,mov,mp4          <- no `wav`
--enable-encoder=ffv1,pcm_s16le
```

The `wav` **demuxer** is enabled and the `wav` **muxer** is not. `WavPcmExportWriter` calls
`format::output_as(&path, "wav")`, so it cannot open at all on that build. The product
exports WAV stems as a feature; the build the job LINKS could not produce one.

This is not a lane being too strict. A test suite that links an FFmpeg which cannot write a
format the product writes is testing a different program, and the four lanes were right to
fail.

## The fix

`configure_args+=(--enable-muxer=wav)` in the link-probe build step, with the reason beside
it. Deliberately NOT added to `FFMPEG_COMMON_CONFIGURE_ARGS`: Android and the release
helper build have their own audited configure lines, and the licence review in
`docs/reference/security-licensing.md` is written against those lists. The muxer is
enabled only where a lane needs it.

## Why the local runs never saw it

This host links the desktop bundle, which enables `wav`, `webm` and the export codecs
(`FFMPEG_HELPER_CONFIGURE_ARGS` / `FFMPEG_EXPORT_CONFIGURE_ARGS`). Every one of these four
lanes passes here, and did before the CI failure. The local green and the remote red were
both correct about their own linked libraries.

That is the recurring shape of this stretch: `cargo test` proves what the code does against
the FFmpeg the DEVELOPER links, and CI proves what it does against the FFmpeg the LINK
PROBE builds. Neither is wrong, and the gap between them is where the product either works
for a person or does not.

## Not claimed

That this is now closed for every format. `describe_export_capability()` reports whether
H.264/AAC, VP9/Opus and FFV1/PCM encoders exist, but **nothing reports whether a MUXER
exists** — `software_export.rs` guards a missing VP9 with `if let Ok(webm)` and asserts
nothing in that case, which is a lane declining to check rather than a capability the
product answers. A predicate such as `capability.can_write("wav")`, asserted once for each
container the product names, would have made this a paragraph in a report instead of three
CI rounds.

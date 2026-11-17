# What the shipped FFmpeg can actually write

Part G asks for a capability matrix "based on the codec, muxer, encoder and
decoder this runtime really carries", and warns explicitly against reading
`ffmpeg` on `PATH`. This is that audit: it asks OR's own packaged helper, and it
is now a command rather than a paragraph.

## The verb

```bash
or export formats [--json]
```

```text
Asked /Users/…/ffmpeg-install/bin/ffmpeg

Containers this build can write:
  image2
  image2pipe
  matroska
  mov
  mp4
  wav
  webm

Video encoders:
  ffv1  h263  h264_videotoolbox  libvpx-vp9  mpeg4  png

Audio encoders:
  aac  libopus  pcm_s16le

Export profiles:
  matroska_ffv1_pcm_s16le — matroska: available
  webm_vp9_opus — webm: available
  mp4_h264_aac — mov: available
```

It spawns `or_core::media_helpers::ffmpeg_executable()` — the same
override → packaged sibling → `PATH` resolution every other media path uses — and
parses its own `-muxers` and `-encoders` listings.

## Two things the implementation learned by being wrong

**`-muxers -encoders` in one spawn prints only the first table.** These are not
accumulating flags: each listing option prints its table and exits when reached.
Measured on the shipped 8.1.3 build, the combined invocation answered with
`Formats:` and stopped, and the first version of this verb reported a build with
no container writers and no encoders at all — every profile "UNAVAILABLE (missing
ffv1, pcm_s16le, …)". A verb that is confidently wrong about a working build is
worse than no verb. It now asks twice.

**The heading is `Formats:`, not `File formats:`.** The documented name comes from
older FFmpeg prose; the 8.1.3 binary prints `Formats:`. The parser lane caught it
because the fixture used the real output rather than the remembered name.

## What this build does and does not carry

| Capability | State | Note |
|---|---|---|
| MP4 / MOV / MKV / WebM / WAV | writable | the seven muxers above |
| H.264 (VideoToolbox) | writable | hardware path, macOS |
| FFV1 (lossless) | writable | the archive profile |
| VP9 + Opus | writable | libvpx + libopus are linked |
| PNG | writable | `image2`/`image2pipe` muxers are present |
| PCM S16LE | writable | `wav` muxer |
| H.263, MPEG-4 part 2 | linked | carried by the MPEG-4 encoder family; no profile drives them |
| **ProRes** | absent | no `prores_ks` in the whitelist |
| **HEVC** | absent | decodes (`hevc` is in the demuxer/decoder list), does not encode |
| **AV1** | absent | neither `libsvtav1` nor `libaom-av1` |
| **FLAC / MP3 / AAC-only / OGG** | absent as encoders | `aac` and `libopus` are the only lossy audio encoders; FLAC decodes but does not encode |
| **TIFF / EXR / GIF** | absent | no encoder, and `gif` is not a muxer in this build |
| `null` muxer | absent | deliberately: probing needs a real output file |

This is a **decode-oriented build**. That is a product decision recorded in
`docs/reference/media-capability-matrix.md`, not an accident: it keeps the bundle
small and the licence surface narrow. Adding ProRes, HEVC, AV1, FLAC or MP3 means
re-running the staged FFmpeg build (`scripts/stage_macos_ffmpeg.sh:145-165`,
`build_linux_ffmpeg.sh`, `build_windows_ffmpeg.sh`) with wider
`--enable-encoder`/`--enable-muxer` lists, which changes the bundled runtime and
its licence notices on all three hosts.

## Why this is not "the export matrix is done"

The mission's export section also asks for **new profile variants** — image
sequence, audio-only, more containers — and a picker that cannot offer an invalid
container/codec combination. This round adds the audit the matrix must be built
on, and nothing it claims. Specifically **not** done:

- `ExportProfile` still has exactly three variants
  (`MatroskaFfv1PcmS16le`, `WebmVp9Opus`, `Mp4H264Aac`) in
  `crates/or_core/src/application/types.rs`; `FfmpegExportProfile` in
  `crates/or_media/src/encoder.rs` mirrors them.
- No image-sequence or audio-only profile exists, even though `png`, `pcm_s16le`
  and the `image2`/`wav` muxers are all present. The writer is built around one
  video stream plus one audio stream and would need a second writer, not a new
  enum arm.
- No preset list, no file-size estimate, no per-profile quality control beyond the
  existing `ExportQuality`.

The audit is the precondition: without it, a profile added for a codec the build
lacks is a menu item whose export fails on its first frame.

## Lanes

| Lane | What it holds |
|---|---|
| `audio_cleanup::build_capability_tests::only_writable_containers_are_reported` | a demux-only container (` D  avi`) is not reported as writable |
| `…::encoder_names_are_read_past_the_flags_column` | the name is the token after the flags column, not the flags |
| `…::a_missing_heading_reports_nothing` | a renamed heading yields an empty list rather than every word in the banner |
| `…::a_blank_line_ends_the_table` | a second section is not swallowed into the previous list |
| `…::encoders_are_split_into_video_and_audio_by_name` | split by known names; a listed-but-unknown name is claimed by neither kind |
| `semantic_cli::export_formats_reports_what_the_ffmpeg_helper_actually_says` | end to end against a scripted helper with a **narrower** build: the verb reports `matroska`/`wav`/`ffv1`/`pcm_s16le`, marks WebM unavailable, and names `libvpx-vp9` as the missing piece |
| `semantic_cli::export_formats_reports_a_missing_helper_as_its_own_failure` | a helper that cannot be run is `ffmpeg_build` / `CLEANUP_BACKEND_UNAVAILABLE`, not a capability table full of `false` |

The second lane is the one that matters: pointing at a **narrower** helper proves
the report comes from the runtime rather than from a table in the source. A
hard-coded capability list passes on a developer machine and lies on any host whose
package differs — which is the failure mode the mission names.

## Host coverage

Measured on macOS 15 / Apple M5 against the pinned
`ffmpeg-8.1.3-macos-image-support` prefix (`ffmpeg version 8.1.3`, Apple clang 21).
Debian and Windows are **not measured for this verb**; the whitelist lives in
`build_linux_ffmpeg.sh` and `build_windows_ffmpeg.sh` and is expected to differ,
which is precisely why the answer is asked at run time.

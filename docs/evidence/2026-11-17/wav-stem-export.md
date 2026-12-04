# A stem takes 1.0 s where the picture takes 66 s

Part G asks for audio-only outputs (WAV/PCM among them). The bundled FFmpeg 8.1.3
already carries the `wav` muxer and the `pcm_s16le` encoder, so this needed no
rebuild — it needed a writer, because the existing one is built around exactly
one video stream plus one audio stream.

## Why a separate writer rather than a flag

`FfmpegExportWriter` owns a scaler, an encoder plan, a hardware frame pool and a
prepare worker. An audio-only export uses none of them, and a "skip the frames"
branch through that state is the kind of conditional that rots: every future
change to the video path would have to be reasoned about in the stem path too.

`WavPcmExportWriter` in `crates/or_media/src/audio_export.rs` is 260 lines: one
PCM encoder, one stream, a sample buffer, and the same staging-directory +
atomic-publish discipline the video writer uses (`publish_completed_export`, so a
failed stem never leaves a partial file at the destination name).

The mixer is **not** duplicated. `export_audio_stem` in
`crates/or_app_bridge/src/preview.rs` calls the same `write_export_audio_until`
helper the video export calls, so a stem cannot drift from the audio inside a
video export — including the limiter, the noise gates and the per-clip DSP.

## The measured difference

Same source project (`/Users/meomeo/Movies/17.orproj`, 10:00, 18 000 frames,
32 MotionScenes, 234 audio clips), same host, same quality choice:

| profile | frames rendered | seconds | output |
|---|---|---|---|
| MP4 / H.264 / AAC | 18 000 | 66.215 | 170 607 474 bytes |
| WAV / PCM S16LE | **0** | **1.035** | 115 200 078 bytes |

`ffprobe` on the stem: `pcm_s16le, 48000 Hz, 2 channels, s16, duration=600.000000`.
Exactly 600.000000 s, not 599.98 — which is the interesting part, because the
writer buffers to 1024-frame blocks and the timeline's audio is not a multiple of
that. A dropped or padded tail would show up here as a duration off by up to
21 ms.

## The four lanes, and the one that had to fail

`crates/or_media/tests/wav_stem_export.rs` reads its own output back **through
FFmpeg** rather than trusting the writer's accounting:

| lane | what it holds |
|---|---|
| `a_stem_carries_exactly_the_samples_it_was_given` | 3 589 frames (deliberately `1024*3 + 517`) round-trip sample for sample |
| `the_file_does_not_depend_on_how_the_caller_chunked` | one write and 97-frame chunks produce identical files |
| `an_empty_stem_is_an_empty_but_valid_wav` | finishing with nothing written yields a header, not a failure |
| `the_stem_is_48k_stereo_16_bit` | the promise in `STEM_FORMAT_DESCRIPTION` is the file's actual format |

The tail lane was proven red by making `finish` clear the buffer instead of
encoding the remainder:

```
the stem must carry every sample: wrote 3589 frames, read 3072
left: 6144  right: 7178
```

3 072 is exactly `1024 * 3`, so the failure names the bug precisely: the block
loop ran, and the remainder vanished.

## One API subtlety worth recording

A WAV's `AVStream` reports `rate() == 0/0` — the rate lives in the codec
parameters parsed from the `fmt ` chunk. The format lane first asserted on the
stream and failed with `left: (0, 0)`, while `ffprobe` on the same file said
`sample_rate=48000`. The lane now reads the decoder's rate, which is the same
field `ffprobe` prints. Asserting on the container's view of a WAV would have
been asserting on a field that is empty by design.

## Surfaces

| surface | state |
|---|---|
| Domain | `ExportProfile::WavPcmS16le`, plus `writes_video()` and `extension()` so a caller asks instead of matching |
| Writer | `or_media::WavPcmExportWriter`, `STEM_FORMAT_DESCRIPTION`, `stem_export_available()` |
| Bridge | `export_audio_stem`; `export_program` returns through it before opening any video writer |
| CLI | `--destination x.wav` selects it by extension; `--profile wav` (aliases `wav_pcm_s16le`, `audio`) names it explicitly |
| Benchmark | `OR_PROJECT_BENCH_PROFILE=wav` |

## What this does not do

- **No image sequence yet.** PNG and `image2` are both in the build, but an image
  sequence is a *video* output with no audio, which is a third shape again
  (numbered files, not one destination, and atomic publication of a directory
  rather than a file). It is the next export slice, not this one.
- **No other audio formats.** FLAC and MP3 encoders are not in this FFmpeg build
  (`or export formats` reports what is), so offering them would be offering an
  export that fails at the encoder.
- **The dialog's simple mode is where it lives.** A stem is the fifth "What is
  this for?" choice and hides the resolution and encoder rows; advanced mode
  lists it among the formats with the same behaviour. It was not in either before
  the follow-up commit, and the check is `ExportProfile.writesVideo` on both
  sides rather than a second condition that could disagree.

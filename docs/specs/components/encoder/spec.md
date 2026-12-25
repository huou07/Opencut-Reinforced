# Specification — Encoder and writer

Status: READY
Last reviewed: 2026-12-22

Scope: the frame-to-bitstream contract inside an export job — the conversion
pipeline, encoder configuration, threaded writer, muxing, and the correctness
evidence a writer change must produce. Profile and job semantics are in
[features/export](../../features/export/spec.md).

Owning documents: [architecture/media-pipeline.md](../../../architecture/media-pipeline.md),
[reference/export-performance.md](../../../reference/export-performance.md) and its
[2026-11-11 campaign page](../../../reference/performance/2026-11-11-webm-writer.md).
Implementation: `crates/or_media/src/encoder.rs`.

## Purpose

The writer is where a performance change is most tempting and most dangerous: it
sits between the compositor's pixels and the user's deliverable. This contract
exists so a writer change can be fast without ever being allowed to change the
picture or the file.

## Requirements

- **R1** The writer MUST encode the frames it is given in order, with the exact
  presentation timestamps and frame count of the request. Dropping, duplicating or
  reordering a frame is a defect.
- **R2** Pixel conversion (packed RGBA → the profile's format, including
  RGBA→YUV420P and channel swaps) MUST run in a way that does not serialise against
  the encoder: the conversion of the next frame may run while the current frame
  encodes.
- **R3** The conversion pipeline MUST be bounded: at most one prepared frame may be
  held in addition to the frame being encoded, so memory grows by one picture and
  not by a queue.
- **R4** The pipeline MUST be disableable on a single binary
  (`OR_EXPORT_PREP=inline`) so paired measurements can attribute a gain to the
  pipeline rather than to the host.
- **R5** Audio MUST be encoded at 48 kHz stereo and muxed with video; an export
  whose decoded audio does not fit the in-memory cache cap MUST stream rather than
  fail or truncate.
- **R6** The container trailer MUST be written before the file is published; a
  file visible at the destination MUST be complete and playable.
- **R7** A writer failure MUST remove staging and MUST NOT leave a partial file at
  the destination (see [features/export](../../features/export/spec.md) R9/R10).
- **R8** Encoder configuration is part of the contract, not an accident: VP9 uses
  `deadline`/`cpu-used`/`crf` from the quality preference (`realtime`/`8`/`36` for
  Speed, `good`/`4`/`32` for Quality), no B-frames, threads clamped to 16 with
  `row-mt=1`, and tiles chosen by size ((2,1) Quality, (2,2) Speed at ≥1280×720;
  (1,0) at ≥640 wide; otherwise none).
- **R9** FFV1 is slice-threaded with a documented thread cap of 16; VAAPI sets an
  explicit quality ladder and a submission depth; NVENC uses its own preset ladder
  (Quality `p5`, Speed `p2`).
- **R10** A writer optimisation MUST either produce byte-identical output for a
  fixed input, revision, profile and frame count, or prove equivalence by identical
  decoded video and audio hashes. A performance claim without one of those proofs
  is not accepted.
- **R11** The writer MUST NOT invent a target bitrate beyond the documented
  formula: `width × height × 3`, clamped to 500 kbit/s–12 Mbit/s, ×1.5 for Quality.
- **R12** The writer MUST NOT read or mutate project state; it consumes frames and
  a profile.

## Data model and invariants

- Output profiles and their stream identities are fixed by
  [features/export](../../features/export/spec.md) R1.
- Staging lives in `.{name}.or-export-{pid}-{sequence}` beside the destination and
  belongs to one job.
- The prep worker is named `or-export-prep` and owns its own scaler, because a
  scaler holds a non-`Send` FFmpeg context.
- Frame timestamps use the sequence time base; audio uses 1/48 000.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `FfmpegExportWriter` | container open, stream setup, muxing, trailer, publish |
| `PackedVideoPrep` | bounded conversion pipeline, worker lifetime, scaler ownership |
| `or_core::replace_published_file` | atomic non-clobbering publish |
| `or_core::hardware` | which encoder is opened, with reasons |

## Errors, cancellation and recovery

- A worker that stops unexpectedly is reported as an export failure with the
  stage, not as a hang.
- Dropping an incomplete writer cleans staging.
- A missing encoder for a profile is reported as unavailable for this build before
  encode starts.

## Performance and resources

- Measured basis for the pipelined writer, 600 frames, same binary, three
  interleaved runs: macOS WebM 72.8/72.3/70.6 → 100.5/96.9/95.0 fps; Debian 35.9 →
  53.0; Windows 21.2 → 28.1. Whole project: macOS 73.3/61.7 → 83.6/79.7, Debian
  37.0 → 54.0, Windows 32.0/20.7 → 30.8.
- The writer is measured against libvpx alone: app 5.857 s (102 fps) against CLI
  5.167 s (116 fps), i.e. 88 % of the encoder's own ceiling, so the remaining head
  room in the writer is small.
- Conversion cost with a `--disable-asm` FFmpeg was 4.63 ms/frame against
  1.63 ms with asm. That gap was a packaging defect, not a writer limit, and it
  was closed on 2026-11-12: the encode row measured 1.59× (2.490 s against
  1.567 s for 300 × 1080p frames) after the flag came off every recipe. See
  [performance/2026-11-12-simd-build.md](../../../reference/performance/2026-11-12-simd-build.md).
- Memory added by the pipeline MUST stay at one prepared picture
  (`PACKED_PREP_DEPTH = 1`).

## Cross-platform behaviour

- The same pipeline runs on all three hosts; the measured gains differ because the
  conversion cost relative to the encoder differs (+36 % macOS, +47 % Debian,
  +33 % Windows on the 600-frame workload).
- Windows FFV1 slices and Media Foundation hardware encoding were measured and
  rejected; see [features/export](../../features/export/spec.md).
- Linux VAAPI submission depth is configurable for re-measurement on another GPU
  (`OR_VAAPI_ASYNC_DEPTH`, `OR_VAAPI_OPTIONS`) without a code change.

## Acceptance criteria

- **AC1** A 120-frame export through each profile produces the expected stream set
  and a positive size.
- **AC2** The pipelined and inline writers produce identical decoded video and
  audio hashes for the same input (the recorded whole-project FFV1 case is
  byte-identical for 120 frames and differs only in container timing metadata at
  full length; decoded pixels plus audio are the gate).
- **AC3** The prepared-frame count never exceeds one beyond the frame being
  encoded.
- **AC4** A writer failure or drop leaves no staging directory and no partial
  destination.
- **AC5** `OR_EXPORT_PREP=inline` reproduces the serial writer on the same binary.
- **AC6** Audio longer than the cache cap streams and the output duration matches
  the video.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_media/tests/software_export.rs::writer_publishes_matroska_with_ffv1_and_pcm_s16le_streams`, `::writer_publishes_webm_with_vp9_and_opus_streams`, `::writer_publishes_mp4_with_the_host_h264_encoder_and_aac_streams` | integration |
| AC2 | decoded-hash tables in [2026-11-11-webm-writer.md](../../../reference/performance/2026-11-11-webm-writer.md); `crates/or_media/src/encoder.rs` unit tests | measurement + unit |
| AC3, AC5 | `PackedVideoPrep` unit tests in `crates/or_media/src/encoder.rs` (`in_flight`, `has_work`, `prep_pipeline_enabled`) | unit |
| AC4 | `crates/or_media/tests/software_export.rs::dropping_an_incomplete_export_preserves_destination_and_removes_staging`, `::webm_missing_encoder_preserves_an_existing_destination`, `::webm_rejects_odd_dimensions_before_creating_output` | integration |
| AC6 | `crates/or_media/tests/software_export.rs` audio drain helpers (`drain_audio`) | integration |

## Non-goals and rejected alternatives

- Rejected: VP9 `tile-columns` 3/4 with `threads` 8 (Windows 15.3–16.3 fps,
  identical bytes); FFV1 slices 4/8/16 (Windows s16 +3.4 % but 28 603 524 →
  28 151 141 B, so the layout change is not free); hardware Media Foundation
  encoding (22 668 163 B vs 2 602 736 B, CLI wrote 0 bytes).
- Measured on the Debian i5-13500T (2026-12-22, 300 frames of the 13-debian
  1080p project, same bytes 16 276 849 B): FFV1 at 16 threads held 104.6–108.4 fps
  against 98.6–98.7 fps at 8 (16-thread peak RSS 793 MB), so the cap is 16.
  A VP9 sweep at 4/8/16 threads held 48.0–48.7 / 44.9 / 48.0–48.7 fps with
  identical bytes; the clamp stays 16. MP4 (h264_vaapi) measured 601 MB peak
  RSS, WebM 951 MB, MKV 793 MB on this 300-frame benchmark.
- Rejected: unbounded prep queues. The prepared frame must be the next frame the
  encoder wants, so depth 1 is both sufficient and the memory bound.
- Rejected: parallel independent writers. One file, one writer.

## Open decisions

- The number of libvpx threads is set from available parallelism clamped to 16. The
  measured libvpx CLI curve on the Windows part (19 745 ms at 1 thread → 10 140 ms
  at 12) suggests the clamp is right; a Debian sweep on 2026-12-22 (4/8/16 threads)
  found 16 no worse than 4 with identical bytes, so the clamp stays 16.
- Whether the writer should expose a hardware-encoder frame path (no readback) is
  undecided and blocked on wgpu external-texture support.

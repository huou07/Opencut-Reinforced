# Specification — Decoder and media preparation

Status: READY
Last reviewed: 2026-12-22

Scope: turning a media source into exact-timed frames and audio chunks, including
seek behaviour, generation/revision rejection, cancellation, resource budgets and
the SAF (Android storage) read path. Import admission is in
[features/media-import](../../features/media-import/spec.md); presenting frames is in
[features/preview-playback](../../features/preview-playback/spec.md).

Owning documents: [architecture/media-pipeline.md](../../../architecture/media-pipeline.md),
[architecture/realtime-plane.md](../../../architecture/realtime-plane.md).
Implementation: `crates/or_media/src/decoder.rs`,
`crates/or_media/src/snapshot_queue.rs`, `crates/or_runtime/`.

## Purpose

Preview latency after a seek is dominated by decode, not by copy or publish. The
decoder contract therefore pins the two things that make that cost predictable:
exactly which frame a request returns, and what happens when a request becomes
obsolete.

## Requirements

- **R1** A decode request names `(project, instance, revision, generation, exact
  time)`. A frame computed for a different generation or revision MUST be
  discarded, never published (see [architecture/spec.md](../../architecture/spec.md) R14).
- **R2** A video request MUST return the frame whose presentation timestamp holds
  at the requested exact time — the last frame at or before it, in the clip's own
  source timeline — not the nearest frame boundary and not a rounded sample.
- **R3** A backward request MUST seek. A forward request MUST continue from the
  current demux position, even when earlier presentation requests were dropped.
- **R4** An explicit seek MUST start a fresh generation; a session MUST retain at
  most one preceding and one lookahead frame, charged to the shared decode budget.
- **R5** A cancelled request MUST return before opening media, and MUST NOT leave a
  partially decoded frame in the cache.
- **R6** A still image MUST hold its first frame for any source time, without
  repeated decoding.
- **R7** Audio decode MUST produce 48 kHz stereo output frames with exact
  timestamps and MUST apply the clip playback rate through a resampler, not by
  stretching timestamps.
- **R8** Frame and audio allocations MUST be bounded by explicit limits; a source
  exceeding them MUST fail with a named limit rather than exhausting memory.
- **R9** The decoder pool MUST stay within the configured in-flight and byte
  budgets; exceeding a budget is a rejected acquisition, not a silent overrun.
- **R10** A source read through a SAF descriptor MUST use seekable I/O and MUST
  return the same metadata and frames as a local file read.
- **R11** Decoding MUST NOT mutate project state.
- **R12** A hardware decode path MUST NOT be assumed: the current path is software
  decode for all release hosts, and enabling a hardware decoder is a contract
  change backed by measurement.
- **R13** A source that DECLARES its colour matrix MUST be converted with that
  matrix, and a source that declares none MUST keep the default this build has
  always applied (BT.601 limited range). The declaration is read from the
  decoded frame, per frame, because a bitstream can change it and a scaler
  cached only by geometry would keep converting with the first one it saw. The
  matrix MUST be part of the scaler cache key for the same reason.
  WHICH side of the conversion the matrix belongs on depends on the output, and
  getting it wrong is a silent no-op rather than an error, so both paths MUST
  state it: a YUV→RGB conversion reads only the input table, so an RGBA frame
  names the source matrix in; a YUV→YUV conversion reads both, so an NV12 frame
  names the source matrix in AND the limited-range BT.601 form out, because
  every NV12 consumer in this tree inverts that form (`fs_main` in
  `crates/or_render/src/lib.rs`). A matrix this build cannot name MUST fall back
  to the default rather than guess.
  The NV12 destination range is load-bearing and MUST be limited; the RGBA
  destination range is not, and a comment that claims it clamps is false —
  measured: passing limited range to a YUV→RGB conversion changes no pixel.

- **R15** For a same-size packed-RGB source (`RGBA`/`BGRA`/`ARGB`/`ABGR`) whose
  frame declares no matrix (the default the build has always applied), the NV12
  destination MAY be produced by the direct BT.601 limited-range conversion with
  a 2×2 box chroma average instead of a swscale frame; tagged matrices, scaling,
  rotation and every other source format MUST keep the swscale path. The fast
  path reuses one output picture per cached scaler state and MUST be proven
  against swscale on the same pixels: `the_packed_rgb_nv12_fast_path_matches_swscale_quality`
  asserts the luma plane is within one count, the chroma within the bounded
  rounding spread, and decoded PSNR above 45 dB on a synthetic edge pattern. On
  the 1080p FFV1 BGRA 13-debian frame measured 2026-12-22, luma differed by 0
  counts, chroma by at most 6 on 290 of ~1.04 M samples above 1, mean 0.0015,
  NV12 PSNR against swscale was 77.39 dB, and reconstruction against the source
  gave 51.09 dB against swscale's 51.01 dB — the direct path is not a quality
  reduction.

- **R14** A SOURCE THIS HOST CANNOT SEE MUST BE ITS OWN ANSWER, not a general
  decode failure. The open happens before the demuxer is asked, because FFmpeg
  reports "no such file" and "this file is not video" as the same class of
  operation failure, so a reader of the error cannot tell a file that has been
  moved from a file that was never right — and the two ask for different actions
  (find the file; replace the clip). `DecodeError::SourceMissing` is therefore a
  variant of its own and MUST stay distinguishable from `Ffmpeg`.
  Anything that PRESENTS a decode failure MUST report a sentence naming the
  action and MUST NOT print the decoder's own words, which name the tool that
  noticed the problem rather than the file that has one: the viewer banner read
  `FFmpeg operation failed: No such file or directory` because it showed
  `errorMessage` verbatim and never looked at `errorCode` at all. The engine's
  detail is kept for a bug report, not for a banner.

## Data model and invariants

- `VideoFrame` carries a descriptor (dimensions, pixel format, colour, timestamp)
  and owned or shared bytes; the descriptor is the identity for cache and lease
  purposes.
- `AudioChunk` carries a timestamp, a sample rate, channels and interleaved
  samples; its sample count MUST equal `frames × channels`.
- Decode limits (current values): software frame ceiling 256 MiB, audio input
  ceiling 1 048 576 samples, audio chunk ceiling 64 MiB, transcription WAV ceiling
  512 MiB and 4 h.
- A session is keyed by `(media id, generation)`; a new generation invalidates the
  previous one.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_media::SoftwareMediaDecoder` | opening, seeking, exact-time frame selection, audio decode |
| `SnapshotQueue` | current-snapshot gating, bounded capacity, drop-on-stale |
| `or_runtime::ResourceBudget` | in-flight and byte accounting per plane |
| `or_app_bridge::preview` | request lifetime, generation tracking, cache of decoded chunks |

## Errors, cancellation and recovery

- A missing or unreadable source is a typed decode error naming the source, not a
  panic and not a silent black frame.
- A cancel returns without opening the file at all where possible.
- A decoder that cannot run on this machine is surfaced at import as
  `DECODE_UNAVAILABLE`, not discovered at the first preview frame.
- A budget rejection is reported with which limit was hit.

## Performance and resources

- Decode cost MUST be attributable per stage: `decoder_open`, `decoder_frame`,
  `composite`, `rb_repack`, `rb_gpu_wait`, `preview_publish`, `preview_render`.
  Tracing adds ≈0.15 ms/frame and is a diagnostic, not a default.
- On the measured Windows host the dominant preview cost after a seek is
  `decoder_frame` (mean 10.43 ms, p99 69.13 ms, max 109.76 ms) against a 2.17 ms
  publish, so a preview regression MUST be attributed to decode before the copy
  path is changed.
- Software 1080p decode on the reference macOS host measures well under one core;
  decode is not the macOS preview bottleneck.
- The hardware-decode gap is recorded, not closed: the vendored FFmpeg build has no
  `h264_videotoolbox` decoder.

## Cross-platform behaviour

- All release hosts use software decode. Windows additionally pays a cold-seek
  penalty several times larger than macOS for the same workload.
- An FFmpeg built with `--disable-asm` decodes H.264 several times slower in the
  measured rows (33.9 → 4.3 ms/frame class of gap), because the flag forces
  `arch=c` and removes SSE/NEON rather than only hand-written assembly. Every
  recipe stopped passing it on 2026-11-12, and the macOS first-party A/B measured
  decode-to-RGBA at 2.28× and decode-to-NV12 at 1.35×. See
  [performance/2026-11-12-simd-build.md](../../../reference/performance/2026-11-12-simd-build.md).
- Android SAF decoding is supported through seekable I/O but is not a release
  target; its device performance is `UNVERIFIED`.

## Acceptance criteria

- **AC1** A seek to an exact time returns the frame at or before that time.
- **AC2** A cancelled seek returns before opening the media.
- **AC3** A stale-generation frame is rejected, not returned.
- **AC4** Sequential forward presentation reuses the decode session; a backward
  request seeks.
- **AC5** A still image returns its first frame for any requested time.
- **AC6** MP3 cover art is ignored when probing and when decoding audio.
- **AC7** A SAF source yields the same metadata and frames as a local file.
- **AC8** Exceeding a documented limit fails with that limit named.
- **AC9** The import decode gate admits only a frame it can actually decode.
- **AC14** A clip whose file has been deleted reports `MEDIA_SOURCE_MISSING`
  with a sentence that names relinking, and a file that is present but that the
  decoder refuses reports `MEDIA_DECODE_FAILED` with a sentence that does not.
  Neither may contain the decoder's own words: the lane asserts the absence of
  `FFmpeg` and of `No such file`. The viewer banner MUST ask the same table, and
  a superseded request (`PREVIEW_CANCELLED`) MUST raise no banner at all,
  because a drag replaces its own requests.
  Verified by `crates/or_app_bridge/src/preview.rs::missing_source_tests::{a_clip_whose_file_is_gone_names_the_file_and_not_the_tool, a_file_that_is_there_and_cannot_be_read_is_a_different_answer}`
  and `apps/or_app/test/widget_test.dart::{a viewer banner names the file, not the decoder that noticed, a superseded preview request raises no banner}`.

- **AC10** A BT.709-tagged file decodes to the colour it declares, an
  untagged file and a file with the matrix erased both keep the default, and
  the NV12 path converts a tagged source into the matrix its consumers invert.
  The assertion is against the numbers a viewer would see (`ffprobe` plus
  `ffmpeg -pix_fmt rgba` on the same file). The tolerance MUST be measured
  rather than assumed: two libswscale builds round the same coefficients
  differently by one count, so a one-count bound goes red on a decoder that is
  right, and the separation that carries the claim MUST be shown to exceed the
  tolerance by a wide margin. A lane's "this would otherwise pass trivially"
  guard MUST compare against what the DEFECT produces, never against a
  different encode of the same picture — the untagged fixture lands within
  two counts of the tagged one's correct answer, so guarding with it proves
  nothing.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_media/tests/software_decode.rs::software_video_seek_produces_an_owned_exact_time_rgba_frame`, `::software_video_preview_holds_the_preceding_source_presentation_timestamp` | integration |
| AC2 | `crates/or_media/tests/software_decode.rs::cancelled_software_video_seek_returns_before_opening_media` | integration |
| AC3 | `crates/or_media/src/snapshot_queue.rs` unit tests; `crates/or_media/tests/decode_throughput.rs` | unit + integration |
| AC4 | `crates/or_media/tests/software_decode.rs::software_video_session_reuses_sequential_decode_and_seeks_on_discontinuity` | integration |
| AC5 | `crates/or_media/tests/software_decode.rs::still_images_hold_the_first_frame_for_any_source_time` | integration |
| AC6 | `crates/or_media/tests/software_decode.rs::seekable_saf_probe_ignores_mp3_attached_cover_art`, `::software_decoder_reads_mp3_audio_through_seekable_saf_io` | integration |
| AC7 | `crates/or_media/tests/software_decode.rs::software_decoder_uses_transient_seekable_io_for_a_saf_source`, `::seekable_saf_probe_returns_metadata_accepted_by_the_core_import_matrix` | integration |
| AC8 | `crates/or_media/src/decoder.rs` limit tests | unit |
| AC9 | `crates/or_media/tests/software_decode.rs::the_import_decode_gate_admits_a_frame_it_can_decode` | integration |
| AC10 | `crates/or_media/tests/software_decode.rs::a_bt709_file_decodes_with_the_matrix_it_declares`, `::an_untagged_file_keeps_the_default_matrix`, `::a_file_that_declares_no_matrix_keeps_the_default_one`, `::the_nv12_path_converts_a_bt709_source_into_the_matrix_its_consumers_invert` | integration |
| AC14 | `crates/or_app_bridge/src/preview.rs::missing_source_tests::a_clip_whose_file_is_gone_names_the_file_and_not_the_tool`, `...::a_file_that_is_there_and_cannot_be_read_is_a_different_answer`, `apps/or_app/test/widget_test.dart::a viewer banner names the file, not the decoder that noticed`, `...::a superseded preview request raises no banner`. **Proven red**: restoring the raw detail and the single `MEDIA_DECODE_FAILED` code fails both preview lanes; classifying `SourceMissing` as unreadable fails the first; showing `state.errorMessage` verbatim fails the banner lane with `Actual: 'FFmpeg operation failed: No such file or directory'`; mapping `PREVIEW_CANCELLED` to a message fails the cancellation lane | unit + widget |
| R9 | `crates/or_core/tests/artifact_throughput.rs::artifact_throughput_by_pool_width` | integration |
| R15 | `crates/or_media/src/decoder.rs::tests::{packed_rgb_formats_convert_with_the_same_channel_order_as_swscale, the_packed_rgb_fast_path_matches_one_swscale_pass_byte_for_byte, the_packed_rgb_nv12_fast_path_matches_swscale_quality}` | unit |

## Non-goals and rejected alternatives

- Rejected on measurement: slice-threaded decode (macOS 123.9 vs 146.9 fps,
  Windows 35.5 vs 43.6 fps — slower); a decoder packet prefetch queue (Windows MP4
  43.0→44.3 fps, unchanged elsewhere, and the gain did not survive contention); an
  exact-target fast path in `frame_at` (Windows seek p50 249.0 vs 260.2 ms, inside
  the measurement spread, because `av_seek_frame` lands before the target); an
  `OR_DECODE_THREADS` sweep whose 6-thread result rested on 7 samples.
- Hardware decode with CPU copy-back, queue-depth increases, packet prefetch and
  the reverted RGBA readback queue were considered and not adopted. On the Debian
  i5-13500T (2026-12-22) VA-API decode was not adopted for the same reason: the
  measured FFV1 workload has no hardware decoder, H.264 software decode was
  already fast, and every hardware path adds a GPU→CPU copy before the compositor.
  Hardware encode (h264_vaapi) remains the MP4 path on this host; the benchmark
  showed it hidden behind the render thread, while NV12 swscale conversion was
  the render-thread cost the direct packed-RGB path removes.
- No proxy or staged decode cache: proxies exist only as a preview-artifact
  foundation.

## Open decisions

- Whether a hardware decode path should be pursued at all is undecided; the
  measured evidence says decode is not the macOS bottleneck and the Windows
  bottleneck would need a zero-copy surface, not a decoder swap.
- The Windows zero-copy texture path is DEFERRED: the bottleneck is cold-seek
  decode, not the copy path, and the Impeller DXGI path needs a stability
  demonstration this host cannot run.

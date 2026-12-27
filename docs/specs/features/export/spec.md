# Specification — Export

Status: READY
Last reviewed: 2026-11-26

Scope: turning a project into a file — profile contract, encoder selection,
destination safety, staging and publication, job behaviour, cancellation and the
evidence an export must produce. Frame production inside the job is in
[components/encoder](../../components/encoder/spec.md); measured throughput rows are
in [reference/export-performance.md](../../../reference/export-performance.md) and its
[dated campaign pages](../../../reference/performance/rejected-experiments.md).

Owning documents: [features/export.md](../../../features/export.md),
[architecture/media-pipeline.md](../../../architecture/media-pipeline.md).
Implementation: `crates/or_media/src/encoder.rs`,
`crates/or_core/src/hardware.rs`, `crates/or_app_bridge/src/api/project.rs`,
`apps/or_app/lib/`.

## Purpose

An export is the product's deliverable. It must produce a file that plays
elsewhere, on every supported host, without silently degrading to a different
codec, and it must fail in a way the user can act on before spending minutes
rendering.

## User-visible behaviour

- The Export dialog lists only the formats this build can actually write, starts
  on the engine's preferred profile, and names the encoder it will use.
- A directory destination, or a folder the system refuses, is reported while the
  dialog is still open, with the folder named and a remedy.
- Progress advances monotonically; cancelling stops the job and leaves no output.
- A finished export shows a receipt naming the produced file and the encoder that
  wrote it.
- Quality (Quality / Speed) is a property of the file, not of the machine.

## Requirements

### Profiles

- **R1** Three profiles are defined: Lossless (Matroska, FFV1, PCM S16LE 48 kHz
  stereo), Delivery (WebM, VP9, Opus 48 kHz stereo) and H.264 delivery (MP4,
  H.264, AAC 48 kHz stereo on desktop). A profile names container, video codec and
  audio codec; it is a preference, not a guarantee that this machine can write it.
- **R2** The profile code MUST NOT branch by operating system. A package carries
  different encoders, and selection resolves from the build's own probe.
- **R3** The encoder preference ladder MUST be walked in order and a candidate
  used only after it is proven on this machine: `h264_videotoolbox`,
  `h264_nvenc`, `h264_mf`, `h264_vaapi`, `h264_open`, `libx264`. A candidate the
  build does not carry is skipped; a candidate whose carrier cannot be proven is
  skipped; a machine with no matching device falls through rather than failing.
- **R4** A candidate's measured canvas floor MUST be applied before it is chosen.
  Media Foundation's `h264_mf` refuses below 48×48, so a tiny canvas MUST NOT be
  assigned to it, and a failure MUST name the canvas rather than claim the machine
  has no H.264 encoder.
- **R5** An explicit encoder override wins when it opened on this machine. When it
  did not, the job MUST fall back to one that did and MUST record the reason; it
  MUST NOT fail on the name alone.

- **R5a** Export MUST refuse a sequence with no frame rate
  (`SEQUENCE_FRAME_RATE_REQUIRED`) rather than guessing one, because the frame
  count of the output is a property of the sequence, not of the clips. A sequence
  with no canvas takes its shape from the first video clip; setting a canvas is
  the only way to state a shape the clips do not already have. Creating a project
  does not set either, so a first export of an assembled sequence MUST be
  preceded by stating both.

### Job behaviour and safety

- **R6** Export MUST capture one project revision and queue bounded background
  work with monotonic frame progress and cancellation.
- **R7** Export MUST NOT mutate canonical project state or increment the revision.
- **R8** The destination MUST be validated before any frame is rendered: a
  directory is rejected; a file that cannot be opened for writing is refused
  without truncating it; the parent's ability to accept a new directory is proven
  by creating and removing one. A refusal MUST carry a typed code
  (`EXPORT_DESTINATION_NOT_WRITABLE`) and the folder path.
- **R9** Output MUST be staged in a private sibling directory beside the
  destination and published only after streams and trailer complete. A failure,
  cancellation or crash MUST clean staging, preserve an existing destination, and
  leave a new destination absent.
- **R10** Publishing MUST be atomic and MUST NOT clobber a different file. An
  existing destination is replaced only by a complete new file.
- **R11** A lossy profile MUST accept a quality preference (`quality` default,
  `speed`) that changes rate control and encoder preset; the lossless profile
  ignores it because it has no rate control.
- **R12** The chosen resolution applies to the output frame size only. Export MUST
  NOT rewrite the project canvas or clip transforms.
- **R13** A job MUST report the encoder it actually opened, including a fallback
  reason, in its snapshot detail and in the receipt.

### Correctness of the produced file

- **R14** An export MUST produce exactly the requested stream set: expected codec,
  expected dimensions, audio at 48 kHz stereo, duration covering the video frame
  count, and a positive size.
- **R15** Preview and export MUST share one timeline evaluation, renderer, text
  rasteriser and effect path. Resolution, quality and scheduling may differ;
  semantics may not. A shortcut that skips the compositor MUST prove it leaves
  the picture unchanged: a clip's static transform, crop, opacity, effects and
  transitions plus whether it is animated at all decide whether handing the
  decoded frame through untouched is the same picture, and an animated clip is
  never eligible even when its static values are the identity. The same rule
  applies to the layout a shortcut expects: a frame MUST be routed by the pixel
  format the decoder actually produced, not by the format that was requested,
  because rotated media cannot be turned by swscale and arrives packed even when
  planes were asked for. Routing it as planes fails the export outright
  (`RENDER_FAILED: viewer source frame has an invalid size or pixel buffer`).
- **R16** The pipeline MUST NOT change the picture relative to the same
  composition rendered for preview: the defined check is PSNR ≥30 dB, ink
  centroid ≤0.5 px, and black stays black. Two readback layouts (RGBA for preview,
  NV12 for hardware H.264) are held to this by one test.
- **R17** Performance changes to the writer MUST NOT change the produced bytes for
  a fixed input, revision and profile at a fixed frame count, or MUST prove
  equivalence by identical decoded video and audio hashes.

### Throughput

- **R18** Throughput requirements are stated per profile, host and build, with the
  workload named. A single small benchmark MUST NOT be presented as the user's
  experience. The current measured basis is recorded in
  [reference/export-performance.md](../../../reference/export-performance.md) and the
  campaign page it names; the requirement is that a change MUST be justified against a paired measurement
  on the same binary and host, with at least three interleaved runs per arm.
- **R19** A benchmark row MUST state its environment: host, revision, build lane,
  FFmpeg configure flags, encoder actually opened, and whether the process ran in
  an interactive desktop session. A row that cannot state these MUST NOT be used
  to claim a regression or an improvement.
- **R20** A delivered file's receipt MUST be readable without writing code:
  `or project receipt --sidecar PATH` reports the project, the clip count and the
  digest the file was rendered with, and with `--project` reports whether the project
  would now render differently, naming the clips that moved rather than saying the
  output "looks different". A receipt naming ANOTHER project MUST be refused by id
  rather than compared: the snapshot comparison returns an empty difference list when
  two project ids disagree, since they share no clips, and reporting that empty list as
  agreement is a false statement about two unrelated files.
- **R22** A capability report MUST name the program that answered it. `or export
  formats` reports `provenance` (`packaged`/`override`/`path`) and `packaged`, and a
  report that did not come from the packaged sibling MUST carry a caution saying so:
  the export writer links its own FFmpeg, so a table printed from a `PATH` helper
  describes a different build, and reading its codec rows as this product's
  capabilities is a false claim about what it can export.
- **R23** Encoding is a MACHINE-WIDE budget, not a per-project one: at most
  `EXPORT_SLOTS` exports may encode at once across every open project, and a
  project that holds no slot must not encode. A request that arrives while the
  machine is full MUST be QUEUED, not refused: the submit path answers a job id at
  once, the job reports `queued` until a slot frees, and the person can cancel it
  while it waits. A queue exists because "wait and try again" is an instruction to
  a person about work the machine can schedule itself, and because a refused
  export is work the person must remember to redo. A waiting job MUST hold NO
  slot, and a waiter cancelled before it starts MUST charge nothing — otherwise
  every change of mind costs the machine capacity. The slot MUST be released by
  the job's own end, whether it succeeded, failed or was cancelled. `EXPORT_GATE_BUSY`
  remains a stable code for a host that predates the queue, and the GUI MUST say
  which project is waiting rather than presenting a queued export as a running one.

- **R24** A profile whose destination is a DIRECTORY MUST be selectable by name, not
  only by the destination's extension. The extension rule cannot express a folder: a
  folder called `episode-frames` has none, so a format that writes one was unreachable
  from every surface that derived the profile that way, and the app's enum did not
  carry it either. A named profile MUST be refused when the destination's extension
  contradicts it, EXCEPT when the profile writes a directory, in which case the folder
  name is not a container. An unknown profile name MUST be refused rather than falling
  back to the extension, because a caller that asked for one format and received
  another reports success for a file nobody wanted. A sequence destination MUST be
  checked as a folder — nonexistent or empty, inside a directory that accepts a new
  entry — and MUST NOT be checked as a file, which would refuse every sequence. The
  format MUST be offered in the GUI with a folder chooser and with the profile NAMED
  to the host, and the summary MUST say the output is a folder rather than a file.
- **R25b** The export dialog MUST name the receipt file the export writes beside
  its output, before the export starts. The engine publishes
  `<output>.snapshot.json` (or `<folder>.snapshot.json` beside a sequence folder)
  on every delivery, and an unannounced file appearing in the folder a person
  chose reads as a mistake or as clutter. The sentence MUST differ for a profile
  whose destination is a directory, because the receipt then sits beside the
  folder rather than among its frames. It MUST be visible without opening the
  advanced rows: the person who meets the extra file is the one who chose the
  folder, not the one who opened the encoder settings.
- **R26** The export dialog MUST state, before the export starts, the largest
  the output is expected to be, and MUST present it as a BOUND ("at most
  about"), never as the size (see the measurements below). It MUST derive the
  figure from the same bitrates and per-frame rules the encoder uses rather than
  from a second table in the UI. A rate-controlled profile is bounded by its
  target video and audio bitrates over the timeline's duration; a lossless
  profile and an image sequence are bounded per frame, because neither targets a
  bitrate at all; a stem is bounded by its PCM rate alone and MUST NOT change
  with the canvas. The row MUST follow the chosen format, quality and
  resolution, and MUST be absent rather than zero when the project cannot supply
  a duration or a frame rate — a bound of 0 bytes is a claim nobody made. A
  project whose sequence settings or preview cannot be read MUST still export:
  the bound is a courtesy, not a precondition.

  The word "about" alone is NOT acceptable, and that is a measured conclusion,
  not a style choice: on `17.orproj` a 1080p Quality MP4 was given a 9.33 Mbps
  target and delivered 1.82 Mbps (912 334 bytes for 120 frames), and the 600 s
  export of the same project came out at 170 607 474 bytes where the target
  allows about 680 MB. The bound's per-frame constants MUST sit ABOVE the tree's
  own measured exports (8 058 353 bytes for 120 FFV1 frames, 23 860 620 for 120
  PNG frames) and below twenty times them, or the figure is either an undersell
  or a shrug.

- **R25f** A delivery's record MUST carry the keyframe interval its encoder was given, so a
  reader holding the file can tell a boundary this build chose from one a library chose.

  The field is `#[serde(default)]`, so every record written before it existed reads as **0** — and
  0 MUST mean *not recorded*, never *no keyframes*. A reader that treated an old record as "no
  boundaries" would refuse to reuse a file that has them, which is a lost optimisation; a reader
  that treated it as "unknown" loses nothing.

- **R25h** A writer continuing after a copied prefix MUST write the prefix into its own
  output, and MUST refuse to copy a prefix ending at the first keyframe.

  The first clause is structural, not stylistic: the writer stages into a new file and
  publishes by renaming over the destination, so a constructor that "continued" a prefix
  written by a separate call would append into its staging file and then rename it OVER the
  prefix — destroying exactly what it claimed to continue. `copy_prefix_from` writes into the
  open muxer instead, which is why appending needed a method rather than a parameter.

  The second clause is what keeps a spliced file startable: a prefix ending at the first
  keyframe covers no frames, and a file with no first frame is not a prefix.

  A copy MUST be made before the first frame is written, because packet order in a stream is
  the order the packets arrive.

- **R25g** A previous encoded delivery MUST be reusable by COPYING its compressed
  packets, never by decoding and re-encoding them.

  The distinction is not an optimisation: a decoded frame re-encoded is a second lossy
  generation (measured 2026-11-30 at worst delta 9 code values, and cumulative over
  repeated reuse), while a copied packet is the same bytes. The price agrees — a full
  96-frame remux through the shipped FFmpeg takes 7 ms, against 6.995 ms to render and
  encode ONE frame — but the correctness argument is the one that decides it.

  A copy MUST round DOWN to the keyframe at or before the requested cut, because a packet
  stream can only be entered at a keyframe; it MUST answer "no prefix" rather than an empty
  file when that keyframe is the first frame; and it MUST answer the frame count it actually
  copied, in frames rather than packets. The stated keyframe interval (R25e) is what makes
  the boundary exist at all.

- **R25e** An encoded delivery MUST name its own keyframe interval, so a boundary in the
  file is a fact about this build rather than about whichever library version opened the
  encoder.

  Nothing set a GOP before, which is why every note about partial reuse said "a keyframe
  boundary this build did not choose": libvpx and libx264 picked their own. The build now
  sets one — **one second of frames at the delivery's own rate**, floored at one frame and
  capped at 600 so a pathological rate cannot ask for an unbounded interval. A zero
  interval means "the encoder chooses" to both libraries, so the floor is what keeps the
  claim honest rather than a defensive tidy-up.

  The value is a PRODUCT decision, not a quality one: it bounds how much of an interrupted
  or partly reusable export has to be re-encoded. A longer interval is a cleaner file and a
  more expensive interruption.

- **R25d** An export of an encoded delivery MUST NOT encode when the delivery it
  would produce is already at the destination. The decision MUST be whole-file or
  nothing: an encoded delivery is one inter-frame stream, so "copy the unchanged
  frames" would mean re-muxing packets across a boundary this build did not choose
  and would produce a file a straight render does not. A delivery MAY be published
  as it stands only when ALL of these agree: the settings digest of the pictures,
  the profile, the quality, the width and height, the frame rate, the encoder the
  writer actually settled on, and the digest of the bytes on disk. A delivery that
  writes what it produced MUST leave a record beside itself naming those parts,
  written only after the bytes are published — a record that could not be written
  MUST NOT turn a delivered export into a failure, and MUST NOT claim to have
  written one. A refusal MUST name the part that moved, in the order a person
  expects: the pictures first, then the encoding. A delivery whose record is absent
  or whose bytes changed under its record MUST NOT be reused, because a record
  beside a file somebody edited describes a file that is gone. The reuse MUST cost
  no encoded frame: the writer settles on its encoder before the decision is made,
  and a decision of "yes" publishes and stops.
- **R25c** An export MUST composite over a background the caller can name, and a
  profile whose encoder stores no alpha plane MUST refuse a transparent request
  rather than delivering black where the caller asked for absence. A profile that
  keeps alpha — the PNG sequence and the lossless Matroska profile — MUST accept
  one, and the request MUST reach the writer as the background it composites on.
  Silence MUST mean each profile's own answer: a matte pass is transparent and a
  delivery is opaque. A caller naming BOTH backgrounds MUST be refused, because
  the last one winning delivers a file whose transparency nobody decided. The
  dialog MUST offer the choice only for a profile that can keep it, and a
  profile change MUST re-derive the default rather than carry a selection the
  new format cannot honour.
- **R25** A frame written for a matte pass MUST keep the transparency of the pixels
  no layer covered. The compositor starts every frame from a background, and the
  delivery background is opaque black; a PNG sequence, whose stated purpose is to be
  laid over something, MUST start from a transparent background instead, or every
  frame arrives fully opaque whatever the project contains and the feature's one
  promise is false. The composited alpha MUST be divided back out of the colour,
  because hardware alpha blending accumulates premultiplied and an untouched
  half-covered glyph would otherwise be stored as half-dark. A delivery path MUST
  keep the opaque background it has always had: a codec that does not store alpha
  must never be handed a hole. Taken from the file, not from the renderer's own
  return value: the claim is about what a writer put on disk.


## Data model and invariants

- `ExportRequest::Start` carries profile, quality, optional performance mode,
  optional encoder name, destination and canvas. Every field is optional except
  the destination and profile, so an older client keeps working.
- Staging paths are `.{name}.or-export-{pid}-{sequence}` beside the destination;
  a staging directory belongs to exactly one job.
- A profile identity is `(container, video codec, audio codec, audio rate,
  channels)`; two names for the same identity are the same profile.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_core::hardware` | candidate list, canvas floor, encoding plan, fallback reasons |
| `or_media::probe_h264_encoders` | what this machine can open, and why not |
| `or_media::describe_export_capability` | which profiles this build can write |
| `or_media::check_export_destination` | destination refusal before encode |
| `or_media` writer | staging, encode, mux, audio, atomic publish |
| bridge/UI | dialog gating, progress, cancel, receipt, surfaced reasons |

## Errors, cancellation and recovery

- Cancellation MUST leave no partial file at the destination.
- An encode failure MUST name the failing stage and preserve the previous file.
- A missing encoder for a profile MUST be reported as unavailable for this build,
  not as a corrupt project.
- An export whose audio exceeds the in-memory cache cap MUST fall back to the
  streaming path rather than fail.

## Performance and resources

- Export throughput is reported per `(profile, host, build lane, workload)` and
  never as a single number for "export". The workload states frame count, canvas,
  quality and source; the lane states debug or release and the FFmpeg configure
  flags; the host states the machine class and whether the session was
  interactive.
- A throughput claim uses at least three interleaved runs per arm on one binary
  (median reported, spread stated) and an idle host. A loaded host understates
  throughput by more than 2x, so a row without a load figure is not a baseline.
- Frame production inside the job is bounded by the writer pipeline in
  [components/encoder](../../components/encoder/spec.md); the job itself must not
  buffer more than the encoder's bounded queue, must stream audio beyond the
  in-memory cache cap, and must keep progress accounting monotonic without
  per-frame allocation.
- Measured ceilings live in
  [reference/export-performance.md](../../../reference/export-performance.md);
  this spec does not restate them, because they move with hardware and with the
  FFmpeg build.

## Cross-platform behaviour

- macOS carries VideoToolbox; Windows carries NVENC and Media Foundation; Linux
  carries NVENC, VAAPI and x264 (x264 is the GPL text shipped only with the Linux
  package).
- Media Foundation's `h264_mf` on the measured Windows host resolves to the
  **software** MFT. Hardware `hw_encoding=1` produced 22 668 163 B against
  2 602 736 B and a CLI encode writing 0 bytes, so hardware Media Foundation is
  rejected, not merely unverified.
- VAAPI is the Linux path for Intel and AMD; `libva` stays a system library and
  the `.deb` declares it instead of bundling one driver generation.
- An FFmpeg built with `--disable-asm` does not merely drop hand-written
  assembly: `configure` falls back to `arch=c` and disables the whole architecture
  extension list, so NEON is gone as well. Measured on macOS arm64 against an
  otherwise identical build of the pinned 8.1.3, that costs 1.59× on the WebM
  writer's encode row (2.490 s against 1.567 s for 300 × 1080p frames) and 2.28×
  on decode-to-RGBA, and 1.43× on the whole 9 142-frame project in MP4 (170.2 fps
  median against 243.4 fps, an `arch=c` control prefix of the exact staged profile
  reproducing the old ceiling). The packaged build MUST NOT be configured with
  `--disable-asm` for release lanes. Current state: every recipe is clean, the
  macOS stage script refuses to reuse a prefix that carries the flag, and
  `scripts/verify_ffmpeg_helpers.py` rejects the option at build-verification time
  (pinned by `scripts/test_verify_ffmpeg_helpers.py`). Windows is verified by
  recipe and by that gate only; the host itself has not run this lane — see
  [performance/2026-11-12-simd-build.md](../../../reference/performance/2026-11-12-simd-build.md).

## Acceptance criteria

- **AC1** Each profile produces a file whose independent probe reads the expected
  container, video codec and audio codec.
- **AC2** On a host without a working H.264 encoder, the dialog omits MP4, names
  the reason, and still starts a WebM export.
- **AC3** A destination that is a directory, or a folder that refuses a new
  directory, is refused before encoding with the folder named.
- **AC4** Cancelling mid-export leaves an existing destination unchanged and no
  new destination.
- **AC4a** A published export is never reported as cancelled. The cancel check is
  the last one before the rename and sits above it; once `finish()` has renamed
  the staging file into place the job marks itself committed, and the recorded
  verdict follows the disk. The forbidden combination is a destination that exists
  together with a cancellation verdict: before 2026-11-13 the check came *after*
  `finish()`, so a cancel arriving during the flush or the trailer was observed
  with a complete file already at the destination and the owner was told the export
  did not happen. Both outcomes are legal — cancel wins and nothing is published,
  or publish wins and the export is delivered — and a swept test asserts exactly
  that disjunction over eight cancel times rather than replaying one interleaving.
- **AC4b** A publish whose rename landed but whose parent-directory sync failed is
  a delivered export with a logged durability caveat, not a failure. The rename is
  what publishes; the directory sync is what makes the *name* survive a power cut.
  Reporting the second as an export failure makes the receipt contradict the
  filesystem, and a caller that cleans up on failure may then delete a good file.
- **AC5** A failed encode leaves no staging directory behind.
- **AC6** A 32×32 canvas does not get `h264_mf`; the plan either picks another
  encoder or names the canvas.
- **AC7** A requested encoder that did not open produces a completed export with
  the fallback recorded in the receipt.
- **AC8** Export leaves the project revision unchanged.
- **AC9** Preview/export parity holds: PSNR ≥30 dB, ink centroid ≤0.5 px, black
  stays black, on a composited frame with text.
- **AC10** A writer optimisation reproduces identical decoded video and audio
  hashes for a fixed input at a fixed frame count.
- **AC11** Delivering a sequence into the folder it reuses from replaces that
  folder in place, and the frames it copies still come from the delivery that
  was there. A refresh that never publishes leaves the old delivery readable.
- **AC12** A sequence with a shutter above zero integrates its frames: a moving
  subject in a delivered frame is wider than the same subject at a closed shutter
  and reaches both before and after the frame's own instant, while a closed
  shutter renders the frame byte-identically to the sampler that runs today.
- **AC13** A change to the sequence's exposure dirties every frame: a plan that
  differs only in its shutter or its canvas reports `dirty_frames == 0..frame_count`,
  a receipt whose clips all agree still reports which exposure setting moved, and
  a plan or receipt written before these fields existed still reads.

- **AC14** A receipt a person is shown names the exposure that moved as a row of
  its own, not only inside the summary sentence: the sentence says WHY the file
  cannot look the same and the row says WHICH setting, and a receipt that listed
  every clip difference and no exposure told a person to look for an edit that was
  not there.

- **R-ONE-ANSWER** A refused export destination MUST be refused with one
  sentence, wherever the refusal is raised. Measured 2026-12-08: the WAV writer
  (`crates/or_media/src/audio_export.rs`), the container writer
  (`crates/or_media/src/encoder.rs::FfmpegExportWriter`) and the preflight the
  app calls before queueing
  (`crates/or_media/src/export_destination.rs::check_export_destination`,
  from `crates/or_app_bridge/src/api/project.rs`) each typed the sentence out.
  They now share `EXPORT_DESTINATION_IS_A_FOLDER`.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC13 | `crates/or_core/src/application/tests/plan.rs::a_shutter_change_dirties_every_frame_because_it_changes_every_frame`, `::a_canvas_change_dirties_every_frame_because_it_resizes_every_frame`, `::a_plan_from_before_the_sequence_settings_reads_as_defaults`; `crates/or_core/src/render_snapshot.rs::tests::a_shutter_or_canvas_change_is_a_difference_a_receipt_reports`, `::a_receipt_from_before_the_sequence_settings_reads_as_defaults`; `crates/or_cli/tests/commands.rs::a_receipt_says_what_a_delivered_file_rendered_and_whether_the_project_moved_on`; `crates/or_app_bridge/src/api/project_media.rs::credit_tests::a_receipt_reports_an_exposure_change_the_clip_rows_cannot_see`; `apps/or_app/test/widget_test.dart::a receipt that only moved its exposure says so` | unit, CLI, widget |
| AC15 | `crates/or_app_bridge/tests/export_refusal_sentences.rs` reads every ALL-CAPS export literal out of `crates/or_app_bridge/src/preview.rs` — the request's own refusals, the submit table's tuples and the running job's codes — and requires one in `exportRefusalSentence` (`apps/or_app/lib/shell/export_flow.dart`). **Proven red**: removing the `EXPORT_QUEUE_FULL`/`EXPORT_JOB_CAPACITY`/`EXPORT_RUNTIME_UNAVAILABLE` clauses gives `a person would read the engine's own words for [...]; add them to exportRefusalSentence` | Rust integration |
| R36 | `crates/or_core/src/jobs/manager.rs::{a_failure_keeps_the_code_its_body_chose, a_failure_with_only_a_message_carries_no_code}`, `crates/or_app_bridge/src/api/project.rs::a_failed_job_names_its_refusal_in_the_view`, `apps/or_app/test/export_flow_test.dart::every refusal code the bridge returns reads as a sentence`. **Proven red**: the record dropping the chosen code reports `left: None / right: Some("EXPORT_MEDIA_DECODE_FAILED")`; a status answer that reports no code reports `left: "" / right: "EXPORT_MEDIA_DECODE_FAILED"`; and the app's table falling through for `EXPORT_MEDIA_DECODE_FAILED` fails `must read as a sentence a person can act on` | unit + widget |
| AC14 | `apps/or_app/test/widget_test.dart::a receipt that only moved its exposure says so` (asserts the `delivery-receipt-sequence-shutter` row and its "Sequence shutter changed" text — red before the row existed, with `Found 0 widgets with key [<'delivery-receipt-sequence-shutter'>]`) | widget |
| AC1 | `crates/or_media/tests/software_export.rs::writer_publishes_matroska_with_ffv1_and_pcm_s16le_streams`, `::writer_publishes_webm_with_vp9_and_opus_streams`, `::writer_publishes_mp4_with_the_host_h264_encoder_and_aac_streams` | integration |
| AC1, AC3, AC4, AC5 | `crates/or_media/tests/software_export.rs::export_rejects_a_folder_destination_before_creating_staging`, `::exporting_over_an_existing_destination_replaces_it_atomically`, `::dropping_an_incomplete_export_preserves_destination_and_removes_staging`, `::webm_missing_encoder_preserves_an_existing_destination` | integration |
| AC4, AC5 | `crates/or_app_bridge/src/preview.rs::a_cancelled_export_publishes_nothing` (cancels from another thread mid-run, requires the cancellation to be reported, the destination to be absent and the scratch directory to be empty) | unit |
| AC4 (pointer path) | `scripts/ui_scenarios/export-cancel.json` — build a ten-clip 60 s composition, export it to the lossless profile, wait for `cancel-export` to exist, press it, and wait for `Export cancelled` (78 steps, PASS on macOS 2026-11-14) | journey |
| AC4a | `crates/or_app_bridge/src/preview.rs::a_published_export_is_never_reported_as_cancelled` (eight trials with the cancel swept across the run; forbids a published destination with a cancellation verdict, and fails on the old ordering with `trial 3: …/out.mp4 was published and the export still reported a cancellation`); `crates/or_core/src/jobs/manager.rs::a_job_that_committed_before_the_cancel_succeeded`, `::a_job_cancelled_before_it_committed_is_still_cancelled` | unit |
| AC4b | `crates/or_media/src/encoder.rs::a_published_file_with_an_unsynced_directory_is_still_a_publish`, `::a_rename_that_did_not_happen_is_still_a_failure`, `::a_clean_publish_is_ok` | unit |
| AC1, AC3 | `scripts/ui_scenarios/export-blocked-destination.json`; `python3 scripts/or_export_probe.py` | journey + probe |
| AC2 | `apps/or_app/test/export_flow_test.dart`, `apps/or_app/test/widget_test.dart` | widget |
| AC6 | `crates/or_core/src/hardware.rs` canvas-floor unit tests | unit |
| AC7 | `crates/or_core/src/hardware.rs` plan tests; `apps/or_app/test/export_flow_test.dart` | unit + widget |
| AC8 | `crates/or_ipc/tests/live_host.rs::export_job_requests_share_the_live_application_and_ipc_route_without_mutation` | integration |
| R5a | `crates/or_app_bridge/src/preview.rs` refuses a sequence with no rate (`SEQUENCE_FRAME_RATE_REQUIRED`, `transport_error`); the assembled-production run in [2026-11-15 production workflow](../../../evidence/2026-11-15/production-workflow-end-to-end.md) proves the positive path after `timeline set-frame-rate` and `timeline set-canvas` | unit + measurement |
| R15 | `crates/or_app_bridge/src/preview.rs::direct_frame_requires_an_identity_full_size_uncomposited_video` (an animated clip is refused by the direct path even when its static values are the identity), `::an_animated_title_paints_the_whole_layer_instead_of_its_rest_pose` (a title whose keyframes move it is not scissored to its rest-pose ink rectangle), `::a_rotated_source_exports_through_the_nv12_path` (a display-rotated clip exports through the NV12-requesting path, where the decoder returns packed frames) | unit |
| R20 | `crates/or_cli/tests/commands.rs::{a_receipt_says_what_a_delivered_file_rendered_and_whether_the_project_moved_on, a_receipt_from_another_project_is_refused_rather_than_read_as_agreement}` — a real project, the sidecar written and read back, one clip moved, and the same receipt offered to a different project. **Proven red** by deleting the project-id check: `a receipt for another project must be refused, not reported as a match` | cli |
| R22 | `crates/or_core/src/media_helpers.rs::{the_provenance_names_where_the_helper_came_from, an_empty_override_is_not_an_override}`, `crates/or_cli/tests/commands.rs::export_formats_says_which_program_answered_and_warns_when_it_is_not_the_packaged_one`, `crates/or_cli/tests/semantic_cli.rs::export_formats_reports_what_the_ffmpeg_helper_actually_says`. **Proven red** by making `is_packaged()` answer `true` for every variant: `a PATH answer must never be reported as packaged` | unit, cli |
| R26 | `crates/or_core/src/hardware.rs::estimate_tests` (five lanes, each carrying a MEASURED byte count from `17.orproj`: the frame-writing profiles are bounded above their own measurement and below twenty times it, a rate-controlled bound is exactly its target bitrate over the duration, a stem is its PCM rate over the duration and does not move with the canvas, a sequence is per frame not per second, an unknown duration bounds nothing), `apps/or_app/test/widget_test.dart::the export dialog estimates the size it is about to write` (a real dialog; the row says "At most about", the size parses back to bytes, and the three intents stay in their measured order — MP4 below FFV1 below PNG). **Proven red three ways**: the lossless per-frame factor dropped tenfold (`an FFV1 bound must not undersell the tree's own export: 1763280 against 8058353`), the PNG factor dropped tenfold (`a PNG bound must not undersell the tree's own export: 2488320 against 23860620`), and the dialog bounding the default profile instead of the chosen one (`Expected: a value greater than BigInt:<1180172290> Actual: BigInt:<714289971>`) | unit, widget |
| R25b | `apps/or_app/test/widget_test.dart::the export dialog says a receipt is written beside the file` — a real dialog, the file sentence, then the sequence choice and its folder sentence. **Proven red** by renaming the key: `Found 0 widgets with key [<'export-receipt-note'>]: []` | widget |
| R25h | `crates/or_media/tests/packet_splice.rs::a_writer_that_copied_a_prefix_and_encoded_the_rest_matches_a_straight_export` — a writer copies the keyframe-at-30 prefix and encodes frames 30..90; the file holds every frame and the first thirty are the source's own bytes; **proven red** by copying past the keyframe (`if at > start + 3 { break }`) | integration |
| R25g | `crates/or_media/tests/packet_splice.rs::{a_copied_prefix_is_the_same_frames_the_source_held (every copied frame is the source's own bytes), a_cut_at_zero_copies_nothing_and_says_so, a_cut_that_lands_between_keyframes_rounds_down_to_one (35 → 30, 65 → 60)}; **proven red** by copying one packet past the boundary → `the answer's frame count is what the file holds: left 32` | integration |
| R25f | `crates/or_core/src/render_snapshot.rs::delivery_interval_tests` (two lanes: a delivery records the interval its encoder was given and round-trips it, and a record written before the field existed reads as `0` — "not recorded", which is a different thing from "no keyframes") plus a real export: `out.webm.delivery.json` carries `"keyframe_interval_frames": 30` for a 30 fps delivery whose file has keyframes at 0, 30 and 60 | unit, integration |
| R25e | `crates/or_media/src/encoder.rs::keyframe_interval_tests` (two lanes: an interval is one second of frames at 24/30/60/29.97/23.976, and it is never zero and never unbounded) plus a real export verified with `ffprobe`: 90 frames at 30 fps carry keyframes at **0, 30 and 60** — one second apart, which is what "a boundary this build chose" has to mean before any partial reuse can cite one | unit, integration |
| R25d | `crates/or_core/src/render_snapshot.rs::delivery_target_tests` (four lanes: a matching delivery is published as it stands, every difference names the part that moved, the pictures are named before the encoding, an encoder never recorded cannot be vouched for), `crates/or_core/src/render_snapshot.rs::delivery_record_tests` (four lanes: a file's digest changes when one byte does, a missing file cannot be digested, a record sits beside its delivery, a record round-trips and refuses a field it does not know), `crates/or_app_bridge/src/preview.rs::delivery_reuse_tests` (five lanes: a matching delivery is reused with no reason, an edited delivery is not reused, a file with no record is never reused, another encoder's delivery is not reused, a render with no snapshot refuses with a reason), `...::delivery_reuse_export_tests::a_second_export_of_an_unchanged_project_encodes_nothing` (a real encode, twice). **Proven red twice**: the encoder comparison deleted (`every_difference_names_the_part_that_moved` and `an_encoder_that_was_never_recorded_cannot_be_vouched_for` FAILED), the quality comparison deleted (same lane FAILED), and the byte digest trusted without comparing it (`a_delivery_whose_bytes_changed_under_its_record_is_not_reused` FAILED) | unit, integration |
| R25c | `crates/or_app_bridge/src/preview.rs::alpha_background_tests` (three lanes: a profile with no alpha plane refuses, the two that store alpha accept, the default belongs to the profile), `crates/or_media/tests/software_export.rs::a_lossless_matroska_export_keeps_the_alpha_channel_it_was_given` (a real FFV1/MKV encode decoded back — pixel 0 alpha 0, pixel 1 alpha 255), `crates/or_cli/tests/semantic_cli.rs::export_verbs_reject_missing_or_malformed_arguments` (both backgrounds refused), `apps/or_app/test/export_flow_test.dart::{a sequence says nothing about a background it does not choose, a transparent background reaches the host for a profile that keeps alpha}`, `apps/or_app/test/widget_test.dart::the export dialog offers a background only where it can be kept`. **Proven red three ways**: the refusal deleted (`an H.264 encode has no alpha plane and must refuse rather than deliver black: true`), the writer forcing alpha opaque (`left: [255, 255] right: [0, 255]`), the choice not passed on (`Expected: true Actual: <null>`), and the control offered for every profile (`Found 1 widget with key [<'export-background-transparent'>]`) | unit, integration, cli, widget |
| R25 | `crates/or_render/tests/composite_background.rs` (five lanes: an empty stack on a transparent background is nothing at all, an empty stack on black is still opaque, the pixels a layer does not cover stay transparent, a transparent frame still carries the colour the layer drew, an opaque background is drawn under the layers), `crates/or_app_bridge/src/preview.rs::png_sequence_alpha_tests::a_png_sequence_keeps_the_alpha_of_the_pixels_nothing_covered` — a real sequence export of one letter, decoded back from `frame_000001.png`. **Proven red twice**: the sequence started from `SyntheticColor::BLACK` again (`a letter on an empty frame covers a small part of it, so most pixels must be absent rather than black`), and the premultiplied alpha was not divided out (`a 60 %-covered red pixel must still be red, not a darker red: [63, 13, 13, 81]`) | unit, integration |
| R24 | `crates/or_media/src/sequence_export.rs::sequence_destination_tests` (five lanes: a new folder is accepted, a file at the destination is refused, a folder holding an older export is refused, an empty folder is accepted, the check leaves nothing behind), `crates/or_app_bridge/src/api/project.rs::export_profile_choice_tests` (three lanes: a sequence is named rather than inferred, every profile resolves from its own extension, only the sequence writes a directory) + `::export_destination_reach_tests` (three lanes through the REAL entry point: a named sequence reaches the writer through a folder destination, a sequence aimed at a file is refused before the writer, an unknown profile name is refused instead of guessed), `crates/or_cli/src/commands.rs::export_profile_choice_tests` (three lanes on `resolve_export_profile`), `crates/or_cli/tests/semantic_cli.rs::a_sequence_destination_is_named_rather_than_given_a_dotted_folder`, `apps/or_app/test/export_flow_test.dart::a sequence names its profile and its folder to the host`, `apps/or_app/test/widget_test.dart::the image-sequence choice names its folder and its profile`. **Proven red four ways**: the named profile ignored (`a named sequence must get past the profile and destination checks`), the extension not resolving back to its own profile, the named profile dropped in the CLI (`left: Ok(Mp4H264Aac) right: Ok(PngSequence)`), and the dialog promising a file for a folder (`Found 0 widgets with text "Next you choose the folder the frames go into."`) | unit, cli, widget |
| R23 | `crates/or_core/src/jobs.rs::{the_export_gate_admits_exactly_its_capacity, an_export_slot_is_released_by_drop_and_by_hand_and_never_below_zero, acquiring_a_held_slot_times_out_then_succeeds_once_it_frees, a_zero_capacity_gate_still_admits_one_export, every_runtime_shares_one_gate}`, `crates/or_app_bridge/src/preview.rs::{a_full_machine_queues_the_export_instead_of_refusing_it, a_cancelled_wait_does_not_charge_the_gate, two_runtimes_share_one_gate_instead_of_one_pool_each}`, `apps/or_app/test/export_flow_test.dart::{a queued export says it is waiting for the machine, a busy machine says so, and the next attempt is not blocked}`. **Proven red** five ways: a capacity off by one, a `Drop` that releases nothing, a waiting job that kept the slot it was waiting for (`left: 2 right: 1`), a waiter cancelled before it started still charging a slot, and the GUI folding `queued` into `running` (`left: "Waiting for the machine to finish another export" right: "Export queued"`) | unit, widget |
| R27 | `crates/or_core/src/application/tests/plan.rs` (fourteen lanes: a frame names only the clips that reach it, the segments cover every frame exactly once, a hidden track is dead and says so, an audio track is dead for its own reason, a change dirties only the frames it can reach, an unchanged project dirties nothing, a project without a frame rate or without content cannot be planned, a frame time comes from the plan's own rate, a plan round-trips through JSON, the frames a clip touches, and more), `crates/or_cli/tests/commands.rs::the_plan_verb_names_the_clip_a_frame_draws_and_what_draws_nothing` (builds a text-clip project through the verbs, asks about frame 30 and about the gap, hides the track and reads the reason, refuses `--at 999`). **Proven red three ways**: dead clips planned into frames (`a dead clip must not be planned into a frame`), every frame dirty when nothing changed (`assertion failed: plan.dirty_frames(&again).is_empty()`), and the past-the-end refusal removed (the CLI lane fails on the complaint text) | unit, cli |
| R28 | `crates/or_core/src/application/tests/plan.rs::a_grade_change_dirties_the_frames_that_clip_covers` (grades one of two clips, requires the plan digest to move and the dirty list to be confined to the graded clip's frames; **proven red** by emptying the per-clip digest — `a grade must change the plan, or nothing downstream can see it`), `crates/or_cli/tests/commands.rs::the_plan_verb_names_the_clip_a_frame_draws_and_what_draws_nothing` (the `--save`/`--since` half: an unchanged project redoes nothing, a graded clip redoes only frames inside `120..180`). Measured on the ten-minute fixture: one grade answers 317 of 18 000 frames (1.8 %), untouched 0 | unit, cli |
| R29 | `crates/or_media/tests/sequence_frame_reuse.rs` — `a_reused_frame_is_the_pixels_it_was_instead_of_a_new_render` (**proven red** by forcing alpha to 255: `a reused frame must carry the alpha it was given, not an opaque copy`), `a_sequence_reports_the_frames_it_holds_by_plan_index` (**proven red twice**: a one-based leak → `left: [1] right: [0]`, and `covers` loosened to `len() >= count` → `a folder holding MORE frames than asked for is from a longer version`), `a_file_that_is_not_png_is_refused…`, `a_reused_frame_of_the_wrong_size_is_refused…`, `a_folder_that_is_not_there_explains_itself…`, `a_stray_entry_is_named_rather_than_ignored` | unit |
| R31 | `crates/or_ipc/tests/live_host.rs::a_host_without_handlers_names_the_missing_runtime_instead_of_failing_silently` holds the refusal code; the product-level proof is a real `or session serve` + `or export start --attach` writing a 2 660 469-byte FFV1 file of 180 frames | IPC host, CLI |
| R30 | `crates/or_media/tests/sequence_frame_reuse.rs` (6 lanes: pixel fidelity **proven red** by forcing alpha to 255, and the inspector's zero-based index and "nothing else" rule **proven red twice**) and `crates/or_app_bridge/src/preview.rs::mod sequence_reuse_tests` (7 lanes: the partial case asserts exactly `[0, 1]` — **proven red** by copying every frame; the shape refusal **proven red** by skipping the check; and `an_export_copies_the_frames_it_does_not_need_to_render` **proven red** by emptying the copy loop) | integration |
| R32 | `crates/or_media/src/sequence_export.rs::sequence_refresh_tests` (eight lanes: a folder of frames may be refreshed, a folder holding something else is refused BY NAME, a file at the destination is still refused, one folder has one answer however it is spelled, the old frames are readable while the new ones are written and gone once they are published, a refresh that never publishes gives the old frames back, refreshing a new folder writes it), `crates/or_app_bridge/src/preview.rs::sequence_reuse_tests::{an_export_can_refresh_the_folder_it_copies_frames_from, a_refresh_with_nothing_to_copy_still_replaces_the_folder}`, `apps/or_app/test/widget_test.dart::delivering to the same folder again still copies what it can`. **Proven red six times**: `sequence_refreshes_in_place` answering false (`the image sequence folder is not empty` from the destination check), the frame-name rule disabled (a folder with notes in it was accepted), the `finish()` cleanup removed, `Drop`'s restore branch replaced by a delete (`Os { code: 2, kind: NotFound }`), the writer keyed on the reuse decision instead of the caller's address (`a refresh must not be refused for being non-empty`), and the GUI dropping a reuse whose source equals its destination (`Expected: '/tmp/same-frames' Actual: null`) | unit, integration, widget |
| AC12, R33 | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests` (ten lanes: a 180° shutter reads six bins centred on the frame at ±5/720, ±3/720, ±1/720, the widest width reads thirty-six instants, a closed shutter reads the instant itself, the window is clipped to the programme, a shutter without a frame rate is refused by name, the average weights colour by coverage — 100-grey at full alpha and 255-red at zero alpha average to `[100, 100, 100, 128]` — identical samples average to the sample, a closed shutter is byte-identical to `render_with_background`, a 180° shutter smears a moving subject from 3 px to 22 px in BOTH directions, and the shutter reaches the NV12 planes). **Proven red five ways**: the program's shutter ignored (`let shutter = ShutterInterval::CLOSED`), a straight unweighted mean in the render loop, `colour += pixel` without the `* alpha` (three lanes), the window started at the frame instead of centred on it (three lanes), and — a mutant that stayed GREEN, which deleted the per-sample cancellation check because `render_with_background` already performs the identical check at its head, so the check was removed rather than kept | unit |
| R34 | `crates/or_render/tests/pipelined_packed_readback.rs` (three lanes: the queued copy equals the waited one at 1920x1080 AND at 318x180 — the second is the size whose 1272-byte rows pad to 1280, **proven red** by repacking with the tight stride, which failed with `318x180: a packed readback must be one RGBA quadruple per pixel, without row padding`, while the aligned size stayed green; two frames queued at once resolve to different pictures, **proven red** by copying from the wrong origin, which the backend refused with a validation error; and a frame that follows an ABANDONED queued readback is still the picture it composited, **proven red** by skipping the drain-and-unmap in `Drop` once the buffers were pooled — before pooling it survived, because every frame allocated its own buffer); `crates/or_render/tests/pipelined_readback.rs` holds the NV12 sibling; the measured overlap is the `--ignored` lane `a_queued_packed_readback_overlaps_the_next_frame` (ratio 1.88–2.09) and `or_app_bridge`'s `export_media_benchmark` | integration + measurement |
| R33 (surfaces) | `crates/or_cli/tests/semantic_cli.rs::sequence_shutter_cli_uses_the_shared_command_and_query_paths` (the command id, the settings read, the no-op, the printed `180° shutter (6 samples per frame)`, four refused widths that leave the revision alone, a missing flag, and closing the shutter as a value rather than a verb), `crates/or_app_bridge/src/api/project.rs::the_sequence_shutter_round_trips_and_a_past_the_bound_width_is_refused` (refused past the bound with `INVALID_SEQUENCE_SHUTTER` and no revision move, a 180° width sticks, setting it again is not an edit), `apps/or_app/test/widget_test.dart::the project inspector changes the sequence shutter` (the row reads `Closed`, a pick sends 5000 and the row then reads `180°`), `crates/or_core/src/timeline.rs::{a_shutter_says_how_many_samples_a_frame_needs, a_shutter_reads_as_the_angle_a_camera_person_names, a_shutter_past_the_bound_is_refused_rather_than_clamped, the_closed_shutter_is_the_default_and_is_not_written}`, `crates/or_core/src/project_document.rs::a_shutter_round_trips_and_a_project_without_one_opens_closed` | unit, cli, widget |
| AC9 | `crates/or_render/tests/preview_export_parity.rs::preview_rgba_and_export_nv12_agree_on_one_composition` | integration |
| AC10 | `crates/or_media/src/encoder.rs` prep-pipeline tests; decoded-hash tables in [2026-11-11-webm-writer.md](../../../reference/performance/2026-11-11-webm-writer.md) | unit + measurement |
| AC1, AC4 end to end | `scripts/ui_scenarios/export-encode.json`, `export-text.json`, `export-formats.json` | journey |
| R-ONE-ANSWER | `crates/or_media/src/export_destination.rs::destination_tests::a_destination_that_is_a_folder_answers_with_one_sentence` — the preflight, the container writer and the WAV writer must all answer with the same sentence. **Proven red** by rewording the audio writer only: `left: "… Choose a file name." / right: "… Choose a file name and try again."` | Rust unit |

- **R27** The renderer MUST be able to say, before drawing anything, which
  clips a frame draws and which clips draw NOTHING, and it MUST give a reason
  for each dead clip that a person can act on — a hidden track, an audio track,
  zero opacity, an empty mask, an empty crop — because "0 clips" alone is an
  answer nobody can argue with. A change to one clip MUST be expressible as the
  FRAMES it can affect, not the clips, since a dead clip cannot make a frame
  differ and naming it would send a renderer to redraw identical frames. A plan
  MUST refuse rather than answer zero when the project has no frame rate or no
  content. A plan's segments MUST end only where the SET of contributing clips
  changes: a fade or a keyframe changes what a clip looks like, not which clips
  contribute, and splitting there would produce one segment per frame.

- **R28** A clip's SETTINGS MUST be part of what the plan knows, not only its
  geometry: a grade, a mask or an opacity that moves changes the picture without
  moving a single frame boundary, so a plan that hashes only identity and span
  answers "nothing changed" about a picture that changed — the commonest edit
  there is. The per-clip digest MUST be the same digest a render snapshot uses,
  because two answers to "did this clip's settings move" is how a re-render skips
  a frame one of them thinks is stale. `dirty_frames` MUST compare both identity
  and settings per frame, and MUST return an empty list only when the two plans
  agree. A saved plan MUST be readable back and compared against a later one, and
  a file that is not a plan this build wrote MUST be refused BY NAME rather than
  read as "nothing changed". A dirty answer MUST be reported as frames and as a
  share of the render, because the number that decides whether a re-render is
  worth starting is how much of it.

- **R37** Every code an export request can fail with MUST have a sentence in the app's
  refusal table, and the set MUST be derived from the engine's own source rather than
  restated: a refusal code is an ALL-CAPS literal in `crates/or_app_bridge/src/preview.rs`,
  and a table that lists them by hand goes stale exactly once per new refusal — silently,
  because the fallback is the engine's own words. `exportRefusalSentence` states this
  rule in a comment today and was wrong about it: three submit failures (a full queue, a
  full job history, a shutting-down runtime) and a cancellation were absent, because the
  submit path returns its code out of a `("CODE", "message")` tuple and a cancelled JOB
  reports its code on the record, so neither shape is a `failure(...)` call beside its
  literal. The comparison MUST fail for the right reason — the count is a floor, not an
  equality — and a code kept deliberately for a stale host MUST be named as such rather
  than silently excepted.

- **R36** A job that FAILS MUST carry the code its body chose, and a status
  answer MUST report it, because the code is what a surface can act on and the
  message is only what a person reads. A job record kept the message alone, so
  every failed export reached the job centre as an empty `error_code` beside
  `the encoder refused the frame: …` — a sentence addressed to whoever wrote the
  encoder. The code and the message MUST travel together from the moment of
  failure, since that is the only place that knows which of "a clip could not be
  decoded", "the sequence frame rate is wrong" or "the renderer stopped early" it
  was; a body that reports only a message MUST NOT have a code invented for it;
  and the engine's words MUST be kept as detail for a bug report rather than
  becoming the sentence a person reads.

- **R35** The SEQUENCE settings that decide what every frame looks like MUST be
  part of both what a plan knows and what a receipt records, for the same reason
  R28 gives about clips: a shutter integrates sub-frame instants for every frame
  and a canvas decides the geometry every clip is scaled into, so either one
  changes the whole render while every clip's own digest stays identical. A plan
  and a receipt written before these fields existed MUST still be readable (they
  read as the defaults, and a project that states otherwise then differs —
  "redo it" is the safe answer for a record that never made the claim), and BOTH
  `dirty_frames` and a receipt comparison MUST name WHICH exposure setting moved
  rather than reporting a count of clips. The audio-side sequence settings are
  deliberately NOT included: a master gain changes no picture, so including it
  would re-render a long sequence for a fader move. A receipt shown to a person
  MUST name the exposure that moved as a row of its own, not only inside the
  summary sentence: the sentence says WHY the file cannot look the same and the
  row says WHICH setting, and a receipt that listed every clip difference and no
  exposure told a person to look for an edit that was not there.

- **R29** Reusing a previous delivery's frames MUST reproduce the PIXELS, not the
  bytes: the frame MUST be decoded and re-encoded, because a staged sequence was
  written by whatever writer version produced it and what has to be identical is
  what a consumer sees. A frame that is not 8-bit RGBA MUST be refused rather than
  accepted as an opaque one — a matte sequence that silently became opaque is the
  failure this whole path exists to prevent. Reading a sequence MUST report the
  frames it holds in the PLAN's index space (zero-based) even though file names
  start at one, and the conversion MUST happen in exactly one place: an off-by-one
  reuses the wrong frame for every frame while every frame still looks plausible.
  A folder MUST NOT be considered usable when it holds MORE frames than the render
  needs (it came from a longer version of the project), and an absent or unreadable
  folder MUST be reported as such rather than as an empty one — "I could not look"
  and "there was nothing to find" lead a caller to opposite decisions.

- **R31** A host that can receive an export request MUST answer it: an IPC host
  attached to a project MUST carry the export and motion-materialisation runtimes the
  app carries; a host started WITHOUT them MUST refuse with a stable code
  (`EXPORT_RUNTIME_UNAVAILABLE`) so a caller can tell "this host cannot export" from
  "this export failed". An agent that can edit a project over IPC and cannot deliver it
  has half a tool. The runtimes MUST be the app's own — a second pipeline in the CLI is
  two answers to one question, and the two would drift.

**R30** A sequence export MAY copy frames from a previous delivery when the
  caller names one, and MUST only copy frames the render plan says this revision
  did not change. A copied frame MUST be reproduced as PIXELS (decoded and
  re-encoded), never as bytes, and a frame that is not 8-bit RGBA MUST be refused.
  Every case in which no frame can be copied MUST be reported in the job's own
  words, naming the cause — no delivery named, no plan for this render, no plan
  beside the folder, an entry that is not a frame, a different length, a different
  shape, or every frame differing — because a reuse that degrades silently leaves
  nobody able to tell a fast export from a broken one. A delivery MUST leave its
  plan beside itself so a later export has something to compare against, and that
  plan MUST be written only after the frames are published.

- **R32** A sequence export MAY be delivered INTO the folder it is copying from,
  and MUST then replace that folder in place rather than refuse it for being
  non-empty: re-rendering an episode after an edit is the ordinary second
  delivery, and answering "choose a new folder" makes the fast path unusable
  exactly when it is worth the most. The replacement MUST be safe in both
  directions — the old delivery MUST be readable while the new one is being
  written (it is moved aside, not deleted), and a refresh that never publishes
  MUST leave the folder holding what it held before rather than an empty folder
  or a half-written sequence. The two addresses MUST be compared as FOLDERS, not
  as strings, so the same folder spelled with a trailing separator or a `.` path
  segment is one place; and a folder that holds anything that is not a frame of
  this sequence MUST still be refused, by name, because replacing it would
  destroy a file the person did not offer.

- **R33** A sequence MAY expose a shutter, and a frame inside it MUST be
  integrated over that interval rather than sampled at an instant. The shutter is
  a SEQUENCE setting stated in ten-thousandths of one frame interval
  (`timeline.sequence.set_shutter`, `or timeline set-shutter --basis-points`,
  the inspector's SHUTTER row), not a per-clip effect: a shutter belongs to the
  camera the programme was shot on, so every frame in a delivery integrates the
  same window. It MUST be stored as one validated value (`ShutterInterval`,
  0..=30 000, a value past the bound REFUSED rather than clamped) that revisions,
  undoes and saves like every other sequence setting.

  The interval is **centred** on the frame's own presentation time — half before
  it and half after — because that is what a shutter does around the instant the
  frame is stamped with. A frame therefore reads timeline times that belong to its
  neighbours, which is the point.

  Integration MUST re-render the PROGRAM at those times, never blend
  already-decoded frames: cuts, holds, reverse, freeze and non-unit
  `playback_rate` are resolved per time by the renderer that already runs for one
  frame, so no second decoder contract exists to get wrong. The sample count is
  derived from the width and is FIXED (one at a closed shutter, otherwise
  `ceil(bp × 12 / 10 000)` with a floor of two, so 180° reads six and the 30 000
  bound reads thirty-six) — never adaptive, because preview and export must agree
  on one scene by construction rather than by tolerance. The window MUST be
  intersected with the programme, so a sample before zero or past the content end
  is not read: inventing black there would darken the first and last frame of
  every delivery.

  Samples MUST be averaged **premultiplied by coverage**, so a pixel absent from
  one sample does not pull the colour of a pixel present in another; a straight
  mean turns "absent in one, white in the other" into mid grey at full coverage
  instead of white at half. The average MUST be taken in the COMPOSITOR'S OWN
  ENCODED SPACE, not in linear light: the layer shader blends `Rgba8Unorm` values,
  so a blurred edge integrated in linear light would disagree with every other
  partially covered pixel the renderer draws (a moving white edge would smear to
  188 where the compositor's own antialiasing says 128). [ADR 0018](../../../adr/0018-integrating-a-frame-in-the-compositors-space.md)
  records the exception and the alternative it rejects.

  Preview and export MUST share ONE integration (`render_integrated`), and the
  NV12 delivery path MUST convert the AVERAGE rather than average planes: chroma
  is subsampled, so a plane-wise mean changes the picture in a way no RGBA
  average does. Cost is linear in the sample count — each sample is a whole
  render — which is why the width is bounded at three frames and why the count is
  derived from the width rather than chosen separately. A closed shutter MUST
  render byte-identically to the frame this build has always rendered.

- **R34** An export MUST NOT block the render thread on a GPU readback it could
  overlap with the next frame. The NV12 delivery path has been queued since the
  pending-conversion round; the packed path — every FFV1 and VP9 delivery — MUST be
  queued the same way, because the same wait is the same cost: on the measured host
  it was 7.9 ms of a 15.3 ms render at 1920x1080, and no decode, rasterisation or
  compositing of the next frame can run while the render thread sits inside
  `device.poll`.

  The queued form MUST return exactly the pixels the waited form returns, for a
  frame size whose row length is NOT already aligned to the backend's 256-byte
  copy alignment as well as for one that is — the aligned case is the one where a
  repack that kept the padding would look correct. Two frames MUST be queueable at
  once, because the export runs a bounded number of frames ahead of the writer.
  A queued frame that is DROPPED (a cancelled export drops the one the writer had
  already taken) MUST wait for its own submission and unmap its buffer before that
  buffer is reused, or the next frame reads a picture nobody composited. Staging
  buffers are pooled per size so a delivery does not allocate 8.3 MB per frame at
  1080p.

  There MUST be ONE readback implementation: the waiting call is the queued call
  resolved immediately, so a difference between the two cannot become a
  difference in how a frame is copied or repacked.

## Non-goals and rejected alternatives

- Not offered: MOV, H.265/AV1 delivery, QSV, AMF, hardware Media Foundation. Each
  needs a licence, platform or build-configuration review this project cannot
  evidence; QSV and AMF would also add build dependencies without a test surface.
- Rejected on measurement: `h264_mf` with `hw_encoding=1` (larger file, CLI wrote
  0 bytes); VP9 `tile-columns` 3/4 with `threads` 8 (no gain on the Windows host,
  identical bytes); FFV1 slices 4/8/16 (a size reduction accompanies the 3.4 %
  gain, so the layout change is not free); concurrent render lanes (one shared
  `wgpu` device serialises at `poll(PollType::Wait)`).
- A performance-mode tier list was retired: there is one mode, Automatic. The old
  `recommended`, `maximum_performance`, `balanced` and `compatibility` names still
  parse and resolve to that one mode.
- Hardware decode with CPU copy-back, queue-depth increases in the decoder, and
  proxy/staged export caches were considered and not adopted.

## Open decisions

- The 2026-11-07 Windows experiment with an ad-hoc asm-enabled MSVC FFmpeg
  aborted the export path with `0xC0000005`, and that crash was never explained.
  The Windows host re-ran the whole export suite at `366fbe6a` on an asm-enabled
  prefix (all three profiles over 9 142 frames, plus 30 encode rows) with no
  crash, so the item is narrowed to that one 2026-11-07 artifact rather than to
  asm builds in general. What remains undecided is why that particular build
  aborted; a strictly flag-only Windows A/B is also still open, because the SIMD
  prefix on that host is an ad-hoc build with extra components and the control
  rebuild did not complete.
- No export runtime exists on a headless `or session serve` host; whether the CLI
  should be able to export without the app attached is undecided.

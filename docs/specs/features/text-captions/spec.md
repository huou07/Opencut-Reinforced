# Specification — Text and captions

Status: READY
Last reviewed: 2026-11-12

Scope: typed text clips, manual caption clips, subtitle interchange (SRT and
WebVTT), local transcription and subtitle delivery. It does not govern the
MotionScene scene format, which reuses this text path under its own spec, nor the
visual language of the title dialog, which is
[design-language.md](../../../design/design-language.md).

Owning documents: [text-captions.md](../../../features/text-captions.md) explains
the surfaces and how to use them.
Implementation: `crates/or_core/src/timeline.rs` (content and formatting),
`crates/or_core/src/subtitle_io.rs` (interchange),
`crates/or_core/src/application/timeline.rs` (the import command),
`crates/or_render/src/text.rs` (shaping and rasterisation),
`crates/or_ai/src/model.rs` and `crates/or_ai/src/transcription.rs` (model
catalogue and proposals), `crates/or_app_bridge/src/transcription.rs` (decode,
job and review service).

## Purpose

A user writes a title or a caption, styles it, and delivers it either inside the
picture or as a subtitle sidecar. An agent does the same through the CLI. The
result must be the same edit on the same validated path, and it must round trip
through a project file and through SRT/WebVTT without silently changing text,
time or style.

## User-visible behaviour

- A text clip renders through the one shared text path. A caption clip renders
  the same way on a Caption track, and both are ordinary clips: selectable,
  movable, trimmable, splittable and undoable.
- Formatting is optional per field and defaults so that a project written before
  a field existed renders identically and serialises identically.
- The Edit Title/Caption dialog edits the same fields the CLI edits, including
  line height and letter spacing, through one clip update.
- A selected title or caption is directly manipulable in the viewer: drag the
  interior to move, drag the corner handle to resize the type, release to commit
  one ordinary clip update.
- Subtitle import produces a new caption track whose cues are ordinary editable
  clips. No hidden overlay is created.
- Local transcription proposes captions for one media item, the user reviews
  them, and applying the reviewed proposal imports a normal caption track. A
  proposal is never applied without review.
- Subtitle export writes the caption clips to SRT or WebVTT. Nothing is burned
  into the picture.

## Requirements

- **R1** Text and caption clips carry no media ID and no source range. A codec or
  query that fabricates one is a defect.
- **R2** Formatting fields are optional, defaulted and omitted from the document
  when they hold their default, so an untouched project stays byte-identical.
- **R3** Font identity is deterministic and bundled: family selection is
  restricted to the bundled sets, and there is no system-font lookup and no
  network font fetch at render time.
- **R4** One text rasteriser serves text clips, captions and MotionScene. A
  second shaping or rasterisation path in the renderer is a defect.
- **R5** Numeric formatting fields are bounded and clamped at the domain edge:
  size 4.0–256.0 pt (`MIN_TEXT_SIZE_MILLI_POINTS` / `MAX_TEXT_SIZE_MILLI_POINTS`),
  line height 800–3000 permille (`MIN_TEXT_LINE_HEIGHT_PERMILLE` /
  `MAX_TEXT_LINE_HEIGHT_PERMILLE`, default 1320), letter spacing −50.0–200.0 pt
  (`MIN_TEXT_LETTER_SPACING_MILLI_POINTS` / `MAX_TEXT_LETTER_SPACING_MILLI_POINTS`,
  default 0). A value outside the bound is rejected by the command, not clamped
  silently in the UI.
- **R6** Caption text is untrusted input and bounded: a caption clip holds at
  most 4096 bytes (`MAX_TIMELINE_CAPTION_BYTES`), a text clip at most 65 536
  bytes (`MAX_TIMELINE_TEXT_BYTES`), and both are enforced on deserialisation as
  well as on command.
- **R7** Subtitle import is bounded before it mutates anything: at most 8 MiB of
  file (`MAX_CAPTION_FILE_BYTES`) and at most 10 000 cues
  (`MAX_IMPORTED_CAPTIONS`), and it reports `CAPTION_FILE_TOO_LARGE`,
  `CAPTION_LIMIT_EXCEEDED`, `CAPTION_FORMAT_UNSUPPORTED`, `CAPTION_FILE_INVALID`,
  `CAPTION_FILE_EMPTY`, `CAPTION_TEXT_TOO_LARGE`, `CAPTION_TIMING_INVALID` or
  `CAPTION_TIME_OVERFLOW` rather than a generic failure. A file that carries the
  signature of a subtitle family this build does not import — ASS/SSA,
  TTML/iTT/DFXP, SBV, LRC, SAMI, MPL2, MicroDVD, SubViewer, SCC or EBU STL — is
  `CAPTION_FORMAT_UNSUPPORTED`, not `CAPTION_FILE_INVALID`; the sniff is bounded,
  reads no more than 256 KiB, and only runs after the parser has already failed.
  The code and its sentence reach the user unchanged: the app gateway translates
  the engine error and the shell shows its message, because a generic "could not
  be imported" leaves a wrong format indistinguishable from a corrupt file.
- **R8** Import preserves exact rational cue times; it does not round them to the
  subtitle's millisecond grid on the way in.
- **R9** Cue formatting that the canonical model cannot store is counted
  (`cues_with_formatting_loss`, `empty_cues_skipped`) and reported to the user
  instead of being dropped silently.
- **R10** Import of one subtitle file is one atomic revision and one undo entry:
  it adds exactly one caption track with all cues, rejects overlapping cues and
  duplicate IDs, and leaves the project unchanged on any rejection.
- **R11** Subtitle export refuses instead of rounding: a cue time that is not
  exactly representable in milliseconds fails with
  `CAPTION_TIME_NOT_MILLISECOND_EXACT`, and the other export failures are
  `CAPTION_LIMIT_EXCEEDED`, `CAPTION_TIMING_INVALID`, `CAPTION_TEXT_TOO_LARGE`,
  `CAPTION_TIME_OVERFLOW` and `CAPTION_EXPORT_TOO_LARGE` (16 MiB,
  `MAX_CAPTION_EXPORT_BYTES`).
- **R12** Export walks every caption track in start order and writes one file. An
  empty project reports `CAPTION_TRACK_EMPTY`; it does not write an empty file.
- **R13** Caption style travels with the clip (position, size, weight, alignment,
  colour, text opacity, optional background), so a reviewed transcription can be
  restyled without being recreated.
- **R14** Transcription runs out of process against a pinned runtime and a
  catalogue-selected model: 16 kHz mono managed WAV of at most 512 MiB
  (`MAX_TRANSCRIPTION_WAV_BYTES`), provider runtime capped at four hours, a
  handshake timeout of 15 s and a stop timeout of 3 s. A provider that exceeds a
  bound is failed, not waited on.
- **R15** A model is downloaded only after explicit consent, only from the
  catalogued source, and is verified by byte size and SHA-256 before it is used.
  An unknown model id is refused rather than guessed at.
- **R16** A transcript proposal is bound to the project, media, revision and
  model identity it was produced for; a proposal for another identity is
  rejected. It is at most 10 000 segments and 8 MiB
  (`MAX_TRANSCRIPT_SEGMENTS`, `MAX_TRANSCRIPT_PROPOSAL_BYTES`).
- **R17** Applying a reviewed proposal goes through the ordinary caption import
  command, so the applied result is an editable caption track with one revision
  and one undo entry.
- **R18** Transcription and subtitle export are runtime activity: neither
  mutates project state, and neither moves `ProjectRevision`.

## Data model and invariants

- Clip content is a closed set: `Media`, `Text`, `Caption`. A text or caption
  clip stores typed text plus optional formatting and carries no media identity.
- Clip timing is exact and half-open, as it is for every clip
  ([editing spec](../editing/spec.md)).
- Track kind is closed: a caption clip lives on a `Caption` track, and importing
  cues creates that track rather than reusing another kind.
- Formatting invariants: omitted means default; present means inside the bound;
  the renderer measures shaped advances, so the background box follows real
  glyph bounds rather than a character-count estimate.
- A model catalogue entry is immutable: id, file name, digest, byte size, licence
  and provenance. A downloaded artefact is only usable while its digest matches.

## Component responsibilities and contracts

- `or_core` owns the caption and text content, the formatting bounds, the
  subtitle parser/serialiser and the import command. It must not depend on the
  renderer, FFmpeg or the speech runtime
  (`scripts/check_or_core_deps.py`).
- `or_render` owns shaping and rasterisation and exposes one text path to the
  preview compositor and to MotionScene.
- `or_ai` owns the model catalogue and the proposal document, including its
  validation; `or_whisper_provider` is the out-of-process adapter.
- `or_app_bridge` owns the transcription job: decoding the managed WAV, starting
  and bounding the provider, holding the proposal and handing it to review.
- `or_cli` exposes the same operations as `captions transcribe`,
  `captions export`, `timeline import-captions` and `timeline set-text`.

## Errors, cancellation and recovery

- A refused import, export or apply leaves project state untouched and surfaces
  the specific code; a partially imported cue set is a defect (R10).
- Cancelling transcription stops the provider within the stop timeout and
  discards the in-flight proposal; a later review of a stale proposal is
  rejected by the identity check (R16).
- A truncated download, a wrong digest or an unreachable network states that
  reason and leaves no usable artefact; staging files are cleaned up so a retry
  starts clean.
- Removing the active model falls back to the catalogue default rather than
  leaving transcription unavailable with no explanation.
- A build without the local speech runtime says so and disables the action
  instead of offering a download that cannot run.

## Performance and resources

- Import must stay bounded by file size and cue count (R7); no import path may
  buffer an unbounded subtitle file.
- Transcription is a background job with a stated runtime ceiling (R14) and must
  not hold the UI thread; progress and cancellation are observable while it
  runs.
- Caption text length is bounded per clip (R6), so rasterisation cost per clip is
  bounded by that limit rather than by project size.
- No measured latency budget is claimed for transcription: the wall-clock cost is
  dominated by model size and host CPU and has not been recorded under a stated
  workload here. That gap is recorded in the test mapping, not invented.

## Cross-platform behaviour

- The bundled fonts and the text path are identical on macOS, Linux and Windows;
  a platform-specific text engine is a defect (R3, R4).
- Transcription requires the pinned runtime. Every packaged desktop build
  carries it (`scripts/stage_desktop_runtime.py`), so packaged parity is
  required; a local debug build without it must degrade as described above.
- Transcription quality and speed on Debian and Windows are **UNVERIFIED**: the
  recorded runs were made on the macOS host. No cross-platform transcription
  claim may be made until one run per host exists.

## Acceptance criteria

- **AC1** A text clip and a caption clip round trip through save and reopen with
  no media ID, no source range and identical formatting.
- **AC2** A project written before line height and letter spacing existed loads
  and re-saves byte-identically.
- **AC3** A formatting value outside its bound is rejected by the command, and a
  value inside the bound survives save and reopen.
- **AC4** SRT and WebVTT import produce exact rational cue times, report
  formatting loss and skipped empty cues, and one atomic revision.
- **AC5** Overlapping cues or a duplicate clip id reject the whole import with no
  partial track.
- **AC6** Subtitle export of a project whose cue time is not millisecond-exact
  fails with `CAPTION_TIME_NOT_MILLISECOND_EXACT` instead of rounding.
- **AC7** Export of a project with no caption clips reports `CAPTION_TRACK_EMPTY`.
- **AC8** A proposal for another project, media, revision or model is rejected.
- **AC9** Applying a reviewed proposal creates one caption track in one revision,
  and undo removes it in one step.
- **AC10** A caption rendered by preview and the same caption composited into an
  export agree within the preview/export parity thresholds
  (PSNR ≥ 30 dB, ink centroid ≤ 0.5 px).

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/src/timeline.rs::typed_text_and_caption_clips_validate_without_media_and_tracks_evaluate_flags_by_medium`; `crates/or_core/src/application/tests/tracks.rs::caption_track_import_is_one_atomic_revision_and_one_undo_entry` | unit |
| AC2 | `crates/or_core/src/timeline.rs::text_style_fields_default_for_old_projects_and_round_trip_when_set` | unit |
| AC3 | `crates/or_core/src/project_document.rs::v6_text_model_round_trips_and_rejects_open_or_out_of_bounds_values`; `crates/or_core/src/timeline.rs::text_style_fields_default_for_old_projects_and_round_trip_when_set` | unit |
| R7 | `crates/or_core/src/subtitle_io.rs::reports_a_recognised_but_unsupported_subtitle_format`, `::keeps_the_generic_failure_for_text_that_is_not_a_subtitle`, `::foreign_format_signatures_do_not_capture_supported_files` | unit |
| R7 | `apps/or_app/test/widget_test.dart::a refused caption file says why it was refused` (the shell shows the engine's sentence, not a generic one) | UI journey |
| AC4 | `crates/or_core/src/subtitle_io.rs::imports_srt_as_exact_rational_times_and_reports_inline_style_loss`, `::imports_webvtt_and_reports_placement_settings_loss` | unit |
| AC5 | `crates/or_core/src/application/tests/tracks.rs::caption_track_import_rejects_overlap_and_duplicate_ids_without_partial_change` | unit |
| AC6 | `crates/or_core/src/subtitle_io.rs::refuses_to_round_project_times_for_subtitle_export` | unit |
| AC7 | `crates/or_cli/tests/mcp.rs` `captions_export` refusal path | CLI contract |
| AC8 | `crates/or_ai/src/transcription.rs::rejects_proposals_for_another_project_media_revision_or_model`, `::validates_provenance_exact_millisecond_times_and_confidence` | unit |
| AC9 | `crates/or_core/src/application/tests/tracks.rs::caption_track_import_is_one_atomic_revision_and_one_undo_entry` (undo/redo); `crates/or_cli/tests/mcp.rs::mcp_captions_transcribe_returns_a_proposal_without_changing_the_project` | unit + CLI contract |
| AC10 | `crates/or_render/tests/preview_export_parity.rs::preview_rgba_and_export_nv12_agree_on_one_composition` | integration |

Recorded test gaps: no automated check asserts that a caption clip renders with
the same glyph bounds the dialog reports (only the shared path is exercised); no
cross-platform transcription run is recorded, so AC-level transcription parity on
Debian and Windows stays UNVERIFIED; the viewer direct-manipulation box is proven
by `scripts/ui_scenarios/text-typography.json` and
`scripts/ui_scenarios/caption-style.json` as journeys, not by a widget test
asserting the committed geometry.

## Non-goals and rejected alternatives

- ASS styling, styled round-trip guarantees, translation, dubbing, speaker
  diarisation and word-level karaoke timing are out of scope.
- A second text rasteriser per surface was rejected: one path keeps preview,
  export and MotionScene in agreement (R4).
- Rounding project times to the subtitle millisecond grid on export was rejected:
  it silently moves a cue, so export refuses instead (R11).
- Storing imported captions as a hidden overlay layer was rejected: a caption is
  a clip, so it is editable, undoable and visible in the timeline (R10, R17).
- Bundling model weights was rejected: they are downloaded after consent and
  verified (R15).

## Open decisions

- **Transcription latency budget.** No wall-clock budget is defined for a
  transcription job. The cost is dominated by model size and host CPU and no
  measurement under a stated workload exists here, so defining a number now would
  invent a target. What would answer it: a recorded run per host (audio minutes,
  model, host class, elapsed p50/p95) for a fixed fixture.
- **Direct-manipulation box proof.** The on-canvas text box is proven by a journey
  only. Whether it needs a widget-level assertion of the drag→command mapping is
  undecided; a deterministic headless guard would answer it.
- **Cross-platform transcription.** Debian and Windows runs are UNVERIFIED. The
  decision to require one run per host before any cross-platform claim is firm;
  the schedule is not.
- **Styled round-trip scope.** SRT/WebVTT styling is dropped and reported today.
  Whether OR should ever write styles back (and to which format) is a product
  decision, not an implementation limit.

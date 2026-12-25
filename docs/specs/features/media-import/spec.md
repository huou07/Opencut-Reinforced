# Specification — Media import

Status: READY
Last reviewed: 2026-12-05

Scope: how an external file becomes a media item in a project — accepted
containers and codecs, refusal semantics, batch behaviour, cancellation, probing
fallbacks and the library surface that follows. What the media pipeline does after
import is in [architecture/media-pipeline.md](../../../architecture/media-pipeline.md).

Owning documents: [features/media-library.md](../../../features/media-library.md).
Implementation: `crates/or_core/src/{media_probe,media_import}.rs`,
`crates/or_app_bridge/src/api/project_media.rs`, `apps/or_app/lib/`.

## Purpose

Import is the first place a project can be made unopenable or unplayable. A file
must be admitted only if this build, on this machine, can actually decode it, and
a refusal must name the reason precisely enough that the user knows whether to
transcode, install a build, or file a bug.

## User-visible behaviour

- Importing several files reports progress per file and a combined result.
- A batch can be stopped; the file in flight finishes and keeps its place, and the
  closing line states what happened.
- An unsupported container or codec is reported as unsupported, never as
  corruption.
- The library lists imported media with metadata, thumbnails and waveforms;
  search filters without touching the project; removing a referenced item is
  guarded.
- A missing source is shown as offline and can be relinked under the same identity.

## Requirements

### Admission

- **R1** A source enters canonical state only through the `media.add` command. No
  import path may write the project document directly.
- **R2** Each source is probed independently. A failed item MUST leave project
  state unchanged while successful items in the same batch remain imported.
- **R3** The accepted matrix is defined in `or_core::media_probe` and MUST be the
  single source of codec truth: MKV/WebM with AV1, VP8/VP9, H.264, H.265, FFV1,
  ProRes, MJPEG, MPEG-4 and similar video codecs plus AAC, Opus, Vorbis, FLAC,
  ALAC, AC-3/E-AC-3 and PCM audio; MOV/MP4/M4V with H.264/H.265/AAC; WAV, MP3,
  Ogg, FLAC, AIFF and AVI single-container files; PNG, JPEG and WebP stills.
- **R4** A container outside the matrix MUST be refused as `UNSUPPORTED_CONTAINER`
  with the container named.
- **R5** A codec outside the matrix, or one this build carries no decoder for,
  MUST be refused as `UNSUPPORTED_CODEC`. A codec whose decoder exists but cannot
  run on this machine MUST be refused as `DECODE_UNAVAILABLE` with the reason —
  both before the item becomes a clip, never at the first preview frame.
- **R6** Import MUST open one real decoder and decode the first video frame, so
  "the decoder exists" is never mistaken for "this machine can decode it".
- **R7** A failed `ffprobe` helper MUST NOT block import: the bridge falls back to
  the in-process libavformat path and applies the identical matrix.
- **R8** Folder import accepts at most 64 supported files, does not follow desktop
  symlinks, and reports an empty or oversized selection before mutating anything.
- **R9** A non-regular path (device, socket, directory) MUST be refused before
  `ffprobe` is spawned.

### Batch behaviour

- **R10** Import progress MUST be reported as imported-of-total with the current
  name, and a completed multi-file batch MUST report the count.
- **R11** Cancellation MUST stop at a file boundary: the file in flight finishes
  and is kept, nothing after it is attempted, and the closing line names how many
  were imported and how many were not. The cancellation flag MUST reset at the
  start of every batch so a stop never leaks into the next one.
- **R12** A partially successful batch MUST name the failures individually; it
  MUST NOT report a single aggregate error.

### Library surface

- **R13** Removing media referenced by timeline clips MUST be refused as a guarded
  command.
- **R14** Relink MUST replace one item's source under the same `MediaId`, preserve
  timeline references, be undoable, and re-probe the new source.
- **R14b** A relink that NAMES which catalogue entry the new bytes are MUST restate
  the recorded credit, and one that says nothing MUST keep it. The engine keeps the
  credit because a move is not a claim that the file stopped being the same asset
  (`inheriting_asset_of`), so a window that only ever called the silent relink left
  a project crediting an asset its bytes no longer were, with no surface able to
  correct it. The window MUST therefore ask the catalogue which entry the
  replacement's bytes are — by recorded length first, and by digest only when a
  catalogue entry has that length, because hashing every relink would cost a read
  of the file a person may have just picked off a slow disk — and MUST call the
  relink that states the id when that entry differs from the recorded one. When the
  bytes are no catalogue entry, the recorded credit is KEPT and the window MUST say
  so rather than imply the credit was corrected. The matching rule lives in the
  core (`or_core::catalogue_entry_for_bytes` compares the recorded length AND the
  recorded digest, and names nothing for an entry that describes no single file),
  because two surfaces deciding "these are the same asset" differently is a licence
  that is stated twice and honoured once.

- **R14c** The BATCH relink (`relink_missing_media`, and `or media relink
  --all-from`) MUST apply the same rule as R14b, because it is the door that
  matches by FILE NAME: a folder of replacements is exactly where a person swaps
  one synthesised sound for another, so a batch that inherited the recorded id
  would relink all four sounds of a project to different ones and go on printing
  the licences of the originals — in the credits list the export dialog hands a
  person to paste. Both the window's "Relink Missing…" and the CLI's `--all-from`
  therefore read the file they are about to relink and restate the id the
  catalogue names for those bytes, and a file that is no entry keeps the recorded
  credit.

- **R15** Opening a project MUST NOT probe media; an offline source MUST be shown
  as offline and MUST not be treated as corrupt.
- **R16** Search filters the library without touching project state; a search with
  no matches names the result and offers a way to clear it. The filter MUST run in
  the CORE, over every item, and a page MUST be a page of MATCHES: the surfaces hold
  one page each, so a match on page three is invisible to both of them and no care in
  either could find it. `total_count` on a filtered page MUST count matches, and every
  other caller of the same query MUST keep the unfiltered answer — the field is
  written only when there is a search, so a request that never asked for one is
  byte-identical to the request this build sent before searching existed. Matching
  MUST be case-insensitive on the FILE NAME, which is the only part every kind of
  source can answer for; a source with no name (a content URI) matches nothing rather
  than silently missing every search. An empty search is the whole library, and
  clearing the field MUST ask the core again rather than leaving the last answer on
  screen.
- **R17** Generated previews (thumbnails, waveforms) are bounded background jobs in
  disposable cache storage with a persistent LRU index; they MUST be regenerable
  and MUST NOT be part of the project. A failed preview keeps a retry control.
- **R19** A media item whose **source file is no longer where the project says it
  is** MUST be reported as missing in the library, with the action that resolves it
  named on the row. A project records a URI, not a copy: a moved, renamed or
  deleted file leaves a clip that plays nothing, and the only other place that
  fact would surface is a decoder error in the viewer — which names neither the
  cause nor the action. A source this host cannot inspect (a content URI, a
  stream) MUST report available rather than falsely missing, and the excuse MUST be
  drawn on the source **kind**, never on a conversion that failed: a `file:` URI
  names a file, so it is always checkable, and a path this platform cannot resolve
  is a file this host cannot see — missing, not available. Measured 2026-11-16: a
  project made on macOS for `file:///private/tmp/clip.mp4`, opened on Windows where
  `Url::to_file_path` refuses a path without a drive letter, reported its deleted
  source as available and the library showed no warning. The question MUST be
  answered ONCE, in the core (`MediaSourceRef::is_available`), because the library
  row is not the only surface that lists a media item: `or media list` prints the
  same row with its format and duration, and a line that omits the warning reads as
  a file that will play. Every surface that lists an item MUST ask that one
  function rather than keeping its own answer.
- **R26** Every path that installs a session MUST clear the remembered filter, and
  MUST refill what the tab shows. Two paths do install one — opening a project file
  and activating a tab that is already live — and the rule was written into the first
  alone, so a tab switch searched the other project with the word just left and left
  the library unread behind a page it had cleared. A rule written in one of two
  places that must both hold is a rule the other place breaks; the pair MUST be
  asserted, not the single site.

- **R25** A remembered filter MUST NOT outlive the project it was typed against.
  Opening another project MUST start with no filter and no pending search, because the
  filter is a memory the shell keeps on the field's behalf: carried across, it loads
  the new project's library narrowed by the old project's word while the field on
  screen is empty, which reads as a library that lost most of its files and offers no
  visible cause. Whatever a surface remembers so it can repeat a request MUST be
  cleared where the subject of that request is replaced.

- **R24** Every request that re-reads the library — the first page, "load more", and
  a refresh caused by an import, a relink or a retry — MUST carry the filter the
  field is currently asking with. A refresh that reads the first page of the WHOLE
  library replaces a filtered list with an unfiltered one while the search text stays
  in the field, so the two halves of one control disagree about what was asked: a file
  the search does not match appears under it. The filter MUST be remembered where the
  request is made rather than re-derived per call site, because the surface that asks
  is not the surface that owns the field.

- **R23** A page's `nextOffset` MUST be an offset into the SAME list the page was
  cut from, and "load more" MUST ask with the filter that produced it. The engine
  answers a search with a page of MATCHES and a `next_offset` counted in matches, so
  a load-more that asked for the next page of the whole library asked a different
  question and appended a different list: rows the search had excluded appeared and
  rows it had matched vanished, leaving a library that was neither. Whatever a
  surface needs to repeat its own request MUST be kept where that request is made
  rather than re-derived from a control it does not own.

- **R22** The search field MUST ask the engine once the typing stops, not once per
  keystroke: the filter walks the WHOLE library per request, so a request per
  character is a walk per character over a library the person is still describing.
  The quiet interval MUST be short enough that a person who has stopped typing does
  not notice it, and the panel MUST keep narrowing its own rows in the meantime so
  the field never looks unresponsive. The control MUST survive an empty result: a
  search that finds nothing is exactly when the person needs to correct it, so a
  field drawn only while the page has rows takes away the cursor and the rest of the
  word at the moment they are most likely to keep typing. Clearing the field MUST
  ask again, and any timer the field arms MUST be cancelled when the window goes
  away.

- **R21** A library search MUST cost the library, not the asking: the filter walks
  every item before a page is cut, so its per-item cost times the library size is
  the keystroke a person waits for. Two implementations of "the file name of this
  source" MUST NOT exist — one reading the URI text and one parsing it — and a fast
  path MUST agree with the parser on every shape it claims and DECLINE (fall back)
  on every shape it does not: a percent escape, a query, a fragment, or a scheme it
  is not. Measured on this host: 20 000 items cost 6.0 ms a keystroke and 100 000
  cost 29 ms, against 0.94 and 4.4 ms once the fold is prepared once per search and
  the name is read off the text rather than through `Url::parse`; the scan itself is
  1 ms of the hundred-thousand figure, so the cost was allocation and parsing rather
  than comparison.

- **R19b** A surface that FILTERS a library MUST NOT report an empty result as a
  fact about the whole library when it has read only part of it. The media panel
  filters the pages it has loaded — fifty at a time — so with two hundred items and
  one page in hand an empty match is a fact about fifty rows, and the sentence
  "No media matches this search." was a claim about the other hundred and sixty-two.
  The same wrong answer the bounded folder walk had to stop giving (`R20`'s
  `search_stopped`): a caller who reads "no match" stops looking. The sentence MUST
  name how many rows were searched and how many exist, and the load-more control
  beside it is the way to widen the search.

- **R20** A project with MANY missing sources MUST be answerable in one command, and
  the batch MUST NOT guess: `or media missing` reports each gone source with the
  files under a caller-named folder whose NAME matches, and
  `or media relink --all-from DIR` applies it — relinking the one match and leaving
  zero or two or more alone, with the candidates named. Two is the case that
  matters: the same file name twice is exactly how two cameras collide, and a
  relink to the wrong one changes the picture while every clip still resolves,
  which is a failure that looks like success. The named folder is bounded in depth
  and entry count, because a person may point it at a home folder — and a walk that
  reaches that bound MUST say so rather than report the file as absent, because
  "not found" is a claim about the whole folder and the walk did not read the whole
  folder. The report is a READ: it MUST NOT move a source. The MATCHING decision
  itself MUST live in the core (`match_missing_source`), because the two surfaces
  find candidates differently — the CLI walks a folder, the app holds a list a
  folder picker returned — and a rule applied twice is a rule that eventually
  differs; the difference here is a relinked file, not a sentence. Two paths for
  the same file is `Ambiguous` and never `One` of them, and the same path twice is
  one candidate rather than an ambiguity, because a picker returning a duplicate is
  not a second copy. BOTH surfaces MUST offer the batch, and the window's version
  MUST send the files the folder pick returned rather than a location it re-derives,
  because the picker has the directory and the project has the sources and neither
  is the other. The batch MUST re-read the revision between files: the previous
  relink moves it, so a batch that sent the revision it started with would fix the
  first file and report a conflict for the rest.
- **R18** A library page that fails MUST say so in a footer with its own retry that
  reloads project state rather than appending a duplicate page; that retry MUST be
  unavailable while a request is in flight.

## Data model and invariants

- A media item holds `MediaId`, source URI, probed metadata and generated preview
  identity. `MediaId` is stable across relink; the URI changes, the identity does
  not.
- Metadata carries duration, dimensions, stream list, sample rate and channel
  layout; a probe that exceeds the stream cap is invalid metadata, not a partial
  import.
- Probe diagnostics are bounded (512 characters) and MUST NOT echo whole file
  contents.
- Cache entries are keyed by media identity plus content identity, never by path
  alone.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_core::media_probe` | accepted matrix, probe parsing, error codes |
| `or_core::media_import` | admission decision, decoder gate, refusal reasons |
| bridge | `ffprobe` invocation with in-process fallback, batch orchestration, cancellation flag |
| `or_media` | decode of the first frame, generated previews, cache |
| Flutter media panel | progress surface, retry controls, search, paging |

## Errors, cancellation and recovery

- Every refusal has a stable string code and a human message; a diagnostic is
  attached only when it is actionable.
- A cancel is not an error and MUST NOT be reported as a failure.
- A retry after a failed preview re-queues exactly that item.
- Import during playback MUST NOT starve the audio cache; the caches have
  separate budgets.

## Performance and resources

- Import of one 1 s clip MUST stay at or under a p95 of 60 ms on the calibration
  host, with a documented Windows override of 120 ms (measured 57.970/64.402 ms
  there, dominated by process creation and Defender scanning). Measured by
  `scripts/bench_quality.py` as `command.import`.
- The library page MUST stay well inside the 1 MiB transport frame; large
  libraries MUST page rather than load everything.
- Generated previews MUST run inside the bounded background job pool; an unbounded
  queue for previews is a defect.

## Cross-platform behaviour

- Desktop reads local files directly; Android uses persistable SAF grants with an
  app-private working copy, bounded by depth and entry count. Android is not a
  release target and its import claims are `UNVERIFIED` beyond the emulator path.
- A packaged macOS build without a usable `ffprobe` falls back to libavformat; the
  behaviour is identical, only the process boundary differs.
- Windows import is materially slower per item because of process creation and
  on-access scanning; that is a documented budget override, not a code defect.

## Acceptance criteria

- **AC1** A supported file imports and produces a timeline-usable media item.
- **AC2** An unsupported container is refused as `UNSUPPORTED_CONTAINER` with the
  container named, and the project is unchanged.
- **AC3** An unsupported codec is refused as `UNSUPPORTED_CODEC`, and a codec whose
  decoder cannot run is refused as `DECODE_UNAVAILABLE` with the reason.
- **AC4** A batch with one bad file imports the good ones and names the failure.
- **AC5** Cancelling mid-batch keeps the in-flight item, attempts nothing further,
  and states the count.
- **AC6** A second batch after a cancelled one is unaffected by the previous stop.
- **AC7** Import works when `ffprobe` is pointed at a missing executable.
- **AC8** Removing a referenced item is refused; relink preserves the `MediaId`
  and timeline references and is undoable.
- **AC9** Opening a project with a missing source does not probe it and does not
  fail.
- **AC11** A filtered library that matches nothing MUST say how much of it was
  searched when more pages exist, and MUST NOT print the sentence that claims the
  whole library. Proven through the real panel with two hundred and twelve items
  and fifty loaded: the sentence names `of 212 items loaded so far` and the
  whole-library wording is absent. Once the search is served by the core the count
  is a count of MATCHES, so the filtered line reads `1 match` rather than `1 of 2
  items` and the empty sentence may speak for the library — both halves are proven
  by `R16`'s lanes, which search a library longer than one page and find a row the
  panel could not have loaded.

- **AC10** Folder import refuses more than 64 files and non-regular entries before
  mutating state.

- **AC12** Every refusal the import path can answer is shown to a person as a
  sentence that names the file and the next move, never as the engine's log line.
  Twenty codes reach this path from three enums (`MediaImportError::code_str`,
  `MediaProbeErrorCode::as_str`, `SourceFingerprintError::code`); all but
  `DECODE_UNAVAILABLE` and `VECTOR_IMPORT_FAILED` — whose engine `Display` already
  writes an actionable sentence, and which `scripts/ui_scenarios/media-decode-refused.json`
  waits for — are answered by `projectErrorMessage`, and the shell keeps no inline
  copy of any of them. Proven by
  `every_media_import_refusal_has_a_sentence_in_the_app_table` (which reads the three
  enums, so a new code fails the day it is added),
  `a refused import says what the file is, not what the matrix is` (the real picker
  path with `UNSUPPORTED_CONTAINER`) and `a refused import names the file, not the
  import matrix` (all fifteen sentences plus the two engine-written ones).

- **AC41** A batch relink whose replacement file is a DIFFERENT bundled asset's
  bytes MUST restate the credit, and one whose replacement is the same asset (or
  no catalogue entry) MUST keep it. Proven through the real window:
  `scripts/ui_scenarios/relink-missing-credit.json` opens a project whose only
  media item records `or-sfx-tick` with its file gone, hands "Relink Missing…" a
  folder holding `or-sfx-click`'s bytes under the name `tick.wav`, and asserts the
  saved project's `project.media.0.asset_id` is `or-sfx-click`; with the bridge's
  batch path sending no id it fails at step 14 with
  `wrong_value: None - expected project.media.0.asset_id to be or-sfx-click but it is or-sfx-tick`.
  One layer down, `crates/or_app_bridge/src/api/project_media.rs::a_batch_relink_restates_a_credit_whose_bytes_are_another_entry`
  asserts the recorded id through the library page rather than the credits
  sentence, because every bundled sound states the same attribution; and
  `crates/or_cli/tests/commands.rs::a_batch_relink_restates_a_credit_whose_bytes_are_another_entry`
  plus `::a_batch_relink_of_the_same_sound_keeps_one_credit` pin the terminal's two
  answers. `crates/or_core/src/asset_catalog.rs::bytes_that_are_not_an_entry_name_no_entry`
  pins the rule's negatives: empty bytes, arbitrary bytes, and — for every entry
  that carries a digest — a buffer of exactly that entry's length filled with
  another byte must name nothing.

- **AC40** Relinking a catalogued item onto a DIFFERENT bundled asset's file
  restates the credit the project records, and relinking it onto ordinary bytes
  keeps the recorded credit and says so. Proven through the real window:
  `scripts/ui_scenarios/relink-credit.json` opens a project whose only media item
  records `or-sfx-tick` while its file is gone, relinks it to `or-sfx-click`'s
  bytes through the row menu, and asserts the saved project's
  `project.media.0.asset_id` is `or-sfx-click`; it fails at step 14 with
  `timeout: {'label_regex': 'Relinked to Click'}` when the window sends the silent
  relink. `apps/or_app/test/widget_test.dart::relinking onto a different bundled
  asset restates the credit` proves the same claim one layer down (one call to
  `relinkCatalogueAsset`, zero to `relinkMedia`), and
  `::a relink onto an ordinary file leaves the recorded credit alone` proves the
  opposite branch (`relinkCatalogueCalls == 0`, `relinkMediaCalls == 1`, the
  recorded `or-sfx-tick` still there, and the sentence "the credit it owes has not
  changed"). The rule itself is proven in the core and the bridge by
  `crates/or_app_bridge/src/api/asset_library.rs::a_digest_names_the_entry_it_is_and_nothing_else`
  and
  `crates/or_app_bridge/src/api/project_media.rs::a_relink_that_names_an_asset_restates_the_credit_and_one_that_does_not_keeps_it`
  — the second fails with `left: Some("or-sfx-tick") / right: Some("or-sfx-click")`
  when the bridge drops the stated id.

## Test mapping

| Criterion | Check | Kind |
| R19 | `scripts/ui_scenarios/missing-media.json` — opens `crates/or_core/tests/fixtures/missing-media.orproj` (a real project whose media was deleted after the clip was placed) and asserts `media-missing-<id>` exists; proven red by reporting every source available, and proven red on Windows by the `file:`-uri escape above | journey |
| R20 | `crates/or_cli/tests/commands.rs::a_media_missing_report_names_each_gone_source_and_its_candidates` (the report names the gone source, its file name and the one candidate under `--search`, and relinks nothing) and `::relinking_a_folder_applies_one_match_and_refuses_two` (one match is applied and the project stops reporting a gap; a name that matches twice relinks NOTHING and reports both paths). **Proven red twice**: without the verb the first reports `unknown media action; expected probe, list, get, add, relink, remove, or clean-audio`; with the ambiguity check replaced by "pick the only-or-first candidate" the second reports `nothing may be relinked when the name is ambiguous: {"relinked":[…/two-copies/a/or-sfx-tick.wav]}`; `::a_batch_relinks_every_source_not_only_the_first` moves TWO files into one folder and requires both to be relinked and the gap count to reach zero, which is what a loop that stopped after its first success would fail; `::a_bounded_candidate_search_does_not_claim_the_file_is_absent` fills a folder with 2 100 entries, none carrying the name, and requires `search_stopped: true` plus the sentence "not read to the end" in the plain text — proven red by returning `stopped: false`, which reports the file as absent about a folder the walk never finished; `crates/or_core/src/media.rs::a_missing_source_matches_one_file_by_name_or_refuses_an_ambiguous_one` (one match, no match, two matches named, the same path twice as one, and a content URI as no answer at all) — proven red by returning the first match for an ambiguous case, which reports `left: One("/a/clip.mp4") / right: Ambiguous(["/a/clip.mp4", "/b/clip.mp4"])`, and `crates/or_app_bridge/src/api/project_media.rs::a_batch_relink_fixes_every_missing_source_not_only_the_first` (two sources moved into one folder, one call, both relinked) plus `apps/or_app/test/widget_test.dart::a moved folder is relinked in one gesture` (the button appears only when something is missing, and the app sends the candidate list it was given) — the bridge lane is proven red by reading the revision ONCE, which reports `1 skipped ["expected project revision is stale (current revision: 3)"]`, and the widget lane by sending an empty list, which reports `Expected: ['/moved/clip.mp4'] / Actual: []` | unit + cli + app |
| R19 | `a_file_uri_for_a_missing_file_is_missing_on_every_platform` and `a_source_this_host_cannot_inspect_is_not_called_missing` in `crates/or_app_bridge/src/api/project.rs`; `crates/or_core/src/media.rs::a_source_is_available_exactly_when_this_host_can_see_it` (the rule itself, including the SAF policy — proven red by reporting a SAF document missing); `crates/or_cli/tests/commands.rs::a_media_line_says_when_its_source_is_gone` (the same item on the CLI, present then deleted — proven red by dropping the note) | unit + cli |
|---|---|---|
| AC1 | `crates/or_core/tests/media_probe_integration.rs`, `media_artifacts_integration.rs`; `scripts/ui_scenarios/existing-project-import.json` | integration + journey |
| AC2, AC3, AC10 | `crates/or_core/src/media_import.rs` unit tests (`an_in_process_probe_is_held_to_the_same_import_matrix`, `a_decoder_that_cannot_run_on_this_machine_is_refused_with_the_reason`, `non_regular_path_is_rejected_before_spawning_ffprobe`) | unit |
| AC3 | `crates/or_media/tests/software_decode.rs::the_import_decode_gate_admits_a_frame_it_can_decode` | integration |
| AC4, AC5, AC6 | `apps/or_app/test/media_import_flow_test.dart` | widget |
| AC7 | `scripts/ui_scenarios/mov-import.json` with `OR_FFPROBE_PATH` pointing at a missing executable | journey |
| AC8 | `crates/or_core/src/application/tests/media.rs`; `apps/or_app/test/library_screen_test.dart` | unit + widget |
| AC9 | `crates/or_core/tests/project_storage.rs` (open validates URIs without probing) | integration |
| AC41, R14c | `scripts/ui_scenarios/relink-missing-credit.json` (17 steps, two fixtures: `scripts/ui_scenarios/relink-credit.orproj` and the folder `scripts/ui_scenarios/folder/` holding the 3 884-byte `or-sfx-click` render under the name `tick.wav`); `crates/or_app_bridge/src/api/project_media.rs::a_batch_relink_restates_a_credit_whose_bytes_are_another_entry`; `crates/or_cli/tests/commands.rs::a_batch_relink_restates_a_credit_whose_bytes_are_another_entry`, `::a_batch_relink_of_the_same_sound_keeps_one_credit`; `crates/or_core/src/asset_catalog.rs::bytes_that_are_not_an_entry_name_no_entry` | unit + cli + app + journey |
| AC40, R14b | `scripts/ui_scenarios/relink-credit.json` (20 steps, two fixtures: `scripts/ui_scenarios/relink-credit.orproj` and the real 3 884-byte `or-sfx-click.wav` render); `apps/or_app/test/widget_test.dart::relinking onto a different bundled asset restates the credit`, `::a relink onto an ordinary file leaves the recorded credit alone`, `apps/or_app/test/catalogue_bytes_test.dart`; `crates/or_app_bridge/src/api/asset_library.rs::a_digest_names_the_entry_it_is_and_nothing_else`, `crates/or_app_bridge/src/api/project_media.rs::a_relink_that_names_an_asset_restates_the_credit_and_one_that_does_not_keeps_it` | unit + app + journey |
| AC12 | `crates/or_app_bridge/tests/refusal_sentences.rs::every_media_import_refusal_has_a_sentence_in_the_app_table` (reads the three enums, floor of twenty), `apps/or_app/test/widget_test.dart::a refused import says what the file is, not what the matrix is`, `apps/or_app/test/project_error_message_test.dart::a refused import names the file, not the import matrix`. **Proven red three ways**: renaming the `UNSUPPORTED_CONTAINER` arm reports `a person would read the engine's own words for ["UNSUPPORTED_CONTAINER"]`; dropping the subtraction of the import enums from the staleness lane reports `these sentences answer codes no timeline or media command returns: ["MEDIA_NOT_REGULAR_FILE"]`; and the widget lane shows the engine's `the media container is not in the import matrix` again | unit + widget |
| AC11 | `apps/or_app/test/widget_test.dart::a search that finds nothing names the part it searched` — the real panel with 212 items and 50 loaded. **Proven red** by disabling the bounded sentence: `Found 0 widgets with text containing of 212 items loaded so` | widget |
| R21 | `crates/or_core/src/media.rs::the_file_name_fast_path_agrees_with_the_parser_and_declines_the_rest` and the existing `media_list_searches_the_whole_library_before_cutting_a_page`, which pins the ANSWER the fast path must keep. **Proven red**: deleting the percent-escape guard makes the fast path read `two%20words.mp4` where the parser reads `two words.mp4` — `left: Some("two%20words.mp4") / right: Some("two words.mp4")`. The measured numbers are in `docs/evidence/2026-11-28/a-search-that-cost-the-library.md` | unit |
| R22 | `apps/or_app/test/widget_test.dart::a search that is still being typed asks the engine once` and `::a search with no match keeps its field and can be cleared`, plus the five earlier search lanes, which now all wait through one `_settleSearch` helper. **Proven red**: asking on every keystroke gives `Expected: empty / Actual: ['h', 'ho', 'hol', 'holi', 'holid']` — `a search mid-word must not reach the engine`; drawing the field only while the page has rows gives `a search that found nothing must not take the field with it` | widget |
| R23 | `apps/or_app/test/widget_test.dart::loading more rows keeps the search that asked for them`. **Proven red twice**: dropping the `query` from the load-more request gives `Expected: 'clip' / Actual: ''` — `loading more rows must ask for more MATCHES, not the library`; and never remembering the query the search asked for gives the same failure, because the request then has nothing to carry | widget |
| R24 | `apps/or_app/test/widget_test.dart::refreshing the library keeps the search that is on screen`. **Proven red**: dropping the `query` from the refresh gives `Expected: 'clip' / Actual: ''` — `a refresh must re-read the page the field is asking for` | widget |
| R25 | `apps/or_app/test/widget_test.dart::opening another project forgets the last search`, which opens a second project through Home after searching the first. **Proven red**: leaving the memory in place gives `Expected: '' / Actual: 'clip'` — `a new project must not be searched with the old one's word` | widget |
| R26 | `apps/or_app/test/widget_test.dart::switching tabs forgets the search of the tab just left`, which puts a word into the first tab, a different word into the second, and returns by the strip. **Proven red twice**: keeping the filter on the tab path gives `Expected: '' / Actual: 'interview'`; and NOT refilling the library after a switch gives the same failure, because the last request is then the one the tab that went out of front made | widget |
| R16 | `crates/or_core/src/application/tests/media.rs::media_list_searches_the_whole_library_before_cutting_a_page` (both holidays across two one-row pages, case folding, a name fragment, no match, absent filter, empty filter, project unchanged); `crates/or_cli/tests/commands.rs::a_media_search_finds_a_source_beyond_the_first_page` (page two is the other match, the empty search does not read as an empty library); `apps/or_app/test/widget_test.dart::a search reaches the engine and finds a row beyond the loaded page` (120 rows, the match on page three). **Proven red** by: the core ignoring the filter (`both holidays match / left: 3 right: 2`), the core filtering the id instead of the name (`left: 0 right: 2`), the CLI dropping `--query` from its accepted flags (`unknown option: --query`), the CLI parsing the flag and omitting it from the request (`left: Number(3) right: 2`), the empty-search sentence folded into the empty library (`an empty search must not read as an empty library: No media items (0 total).`), the shell never asking (`the field must ask the engine, not only the rows in hand`, `Expected: 'holiday' / Actual: ''`), and the field never notifying (`Expected: 'holiday' / Actual: ''`) | core, CLI, widget |
| AC1 end to end | `scripts/ui_scenarios/existing-project-import.json` | journey |

## Non-goals and rejected alternatives

- Proxy generation exists as a cache foundation, not as an exposed workflow; a
  user-facing proxy toggle is deferred.
- Bulk offline relink, archive/pinned organisation and consolidation are deferred.
- Admitting a file whose decoder fails and letting the first preview frame report
  the error was rejected: it produces a clip that cannot play and a late, vague
  error.
- Reporting an unsupported codec as corruption was rejected: it sends the user to
  the wrong remedy.

## Open decisions

- Representative camera-media compatibility is not measured; the matrix is a
  container/codec claim, not a claim about every camera file.
- Large-library cache behaviour is MEASURED at five thousand items (2026-11-27):
  the project file reaches **4.2 MB**, reading it takes **11 ms**, writing it back
  takes **4 ms**, one page of a hundred items takes **18 ms** in a release build and
  **155 ms** in a debug one, and the per-item cost of an import stays dominated by
  the ffprobe (**~45 ms**) rather than by the library's size — adding a source costs
  **59 ms** at five thousand items against **50 ms** at zero. Two lessons are
  recorded with the numbers: a measurement taken against the DEBUG binary reads
  about eight times slow and would have sent this round hunting a defect that does
  not exist, and `media list`'s own cost is the process start (2–3 ms) plus the
  document read, so the paginated query is not where a large library hurts. What is
  still unmeasured is the app's SCROLL and thumbnail behaviour at that size, which
  needs a running window rather than a command.
- The WINDOW at that size is now measured too, and the answer is that layout does
  not scale with the row count: a five-thousand-item list lays out in **367 ms** on
  this host, and a two-thousand-item list in **371 ms** — the same wall clock, because
  `ListView(children:)` LAYS OUT lazily even though it constructs its children
  eagerly. A lane now pins it (a five-thousand-item library must lay out inside a
  second), and the measurement is printed as `MEDIA_ROW_LAYOUT` so a later change to
  the panel has a number to beat rather than a claim to trust. Two of this round's
  three hypotheses about that list were wrong — that `ListView(children:)` would
  build every row, and that cost would grow with the count — and both were wrong in
  the same direction: the framework was already doing the thing the code looked like
  it was not. The remaining unmeasured surface is SCROLLING that list at that size,
  which needs a running window rather than a widget test.
- The offline/bulk-relink workflow that used to be listed here is CLOSED by R20, and
  the batch cost was measured rather than guessed (~45 ms per file: one probe plus a
  document read and write per relink, ~1.8 s at forty files).
- Android physical-device import performance is `UNVERIFIED`.

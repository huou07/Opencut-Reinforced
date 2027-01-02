# Specification — Project lifecycle

Status: READY
Last reviewed: 2026-12-22

Scope: create, open, save, recover, close and relink — the contract that decides
whether the user's work survives. Project-file structure is in
[architecture/project-format.md](../../../architecture/project-format.md); the
save/recovery invariants it inherits are in
[architecture/spec.md](../../architecture/spec.md) R17–R20.

Owning documents: [features/project-lifecycle.md](../../../features/project-lifecycle.md),
[architecture/project-format.md](../../../architecture/project-format.md).
Implementation: `crates/or_core/src/project/`, `crates/or_core/src/application/`,
`apps/or_app/lib/shell/`.

## Purpose

A video project represents hours of work that exists nowhere else. The lifecycle
contract exists so that no ordinary action — closing, crashing, switching
projects, saving over a newer file, opening a project whose media moved — can
silently destroy it.

## User-visible behaviour

- New project: enter a title, the save dialog suggests a safe `.orproj` name, the
  user may choose another location.
- Editing never implies saving. Save is explicit and atomic.
- Closing, switching or quitting with unsaved work asks first and names the
  consequence.
- After a crash, opening the project offers the recovery checkpoint; the user can
  inspect it, apply it or discard it.
- A save over a file another writer has updated is reported as a conflict, not
  silently applied.
- A project whose media moved still opens; the media show as offline and can be
  relinked one at a time.

## Requirements

- **R1** A new project MUST derive a safe `.orproj` filename suggestion from the
  entered title and MUST let the user choose another location or name through the
  platform save dialog.
- **R2** Save MUST be explicit, MUST write atomically through a temporary sibling,
  and MUST be guarded by an exact-base check so a concurrent writer cannot be
  clobbered. A failed save MUST preserve the existing destination byte-for-byte.
- **R2a** "Unsaved" MUST mean the live document differs in content from the
  saved file: comparing it ignores the revision counter, so undoing back to the
  saved picture is saved again. The same rule decides the close guard and
  whether an autosave has anything to write — a revision that moved is
  bookkeeping, and bookkeeping MUST NOT be reported to the person as work.
- **R3** Autosave MUST write only the recovery sidecar — every 30 s while dirty —
  and MUST NOT overwrite the canonical project file. A successful save MUST remove
  the checkpoint it supersedes, so the app never reports its own saved litter as a
  stale recovery copy. A checkpoint this session did not write is never removed by
  a save. The sidecar schema 2 (2026-12-28) stores the recovery document plus the
  base's identity — project id, base revision and a digest of the user content
  `same_user_content` compares — instead of a second full copy of the base, so a
  13 MB project writes a 13 MB sidecar, not 26 MB; schema 1 sidecars still read,
  inspect and apply. When the canonical file moved under a dirty session, autosave
  MUST write one salvage copy (`recovered-r<rev>-<stamp>.orproj`) for each distinct
  live state — a repeated tick with the same content writes nothing — and MUST
  prune that project's older salvage copies, keeping the newest
  (`MAX_SALVAGE_COPIES`) and never removing the one just written or another
  project's files. Autosave MUST NOT re-read and decode the canonical or the
  sidecar twice per tick; a checkpoint reads each once.
- **R4** Recovery inspection, apply and discard MUST be explicit user actions; the
  checkpoint MUST NOT be applied automatically on open.
- **R5** Opening MUST validate stored media URIs without opening or probing the
  sources. An offline source MUST NOT prevent the project from opening.
- **R6** A save whose base revision is stale MUST be rejected as a conflict the
  user resolves. There is no silent overwrite and no automatic retry.
- **R7** Schema migrations MUST run on open: every stored older version MUST load
  at the current schema; an unknown future version MUST be rejected with a typed
  error rather than partially read.
- **R8** Relink MUST replace one item's source under the existing `MediaId`,
  re-probe it, preserve every timeline reference to that item, and be undoable.
- **R9** Recent projects MUST show the saved name; renaming a project MUST update
  the recent display name without changing its last-opened time.
- **R10** A project file over the size limit, a non-regular path, an invalid UTF-8
  or an invalid codec payload MUST be rejected before decoding, and MUST NOT
  create or truncate a destination.
- **R11** Closing a dirty project MUST be refused unless the user confirms, and a
  host shutdown with a dirty project MUST NOT discard the recovery checkpoint.
- **R12** The canonical file MUST remain the single source of truth: runtime
  session history MUST NOT be persisted into it.
- **R13** An explicit save MUST outlast a destination another program holds, for
  a budget measured against the worst observed stall rather than a frame, and
  MUST re-check its saved base between attempts. The file layer's own window
  (R2's 267 ms) is sized for a contended **destination** — one scanner pass over
  one file — and measured 2026-11-26 on a loaded Windows host a project file
  stayed un-replaceable for **3.688 s**, which is a contended **machine**. A save
  is a user-initiated action whose entire cost is the wait and whose failure costs
  the edit, so the budget MUST beat that measurement with margin. The retry MUST
  live above the file layer so the same stall cannot block the autosave. Because a
  destination busy for seconds is exactly where another process may have written,
  the saved base MUST be re-read between attempts and a newer file MUST stop the
  save as `PROJECT_FILE_CHANGED` — this is the retry R6 forbids, which is a retry
  of a **revision** conflict, and it stays forbidden. A permanent failure MUST NOT
  be retried. A save that takes longer than a person would call instant MUST say
  so on the surface that asked for it, and a save that lands at once MUST NOT.
- **R14** Publishing a finished file MUST outlast the same held destination, on
  the same budget, for a stronger reason than a save has: the file behind a
  publish is the product of the entire render, so failing to land it because a
  viewer had the previous file open for half a second discards minutes of work
  and leaves the owner with nothing. A publish MUST report a held destination as
  `DESTINATION_BUSY` rather than a permission failure — the raw Windows code is
  `ERROR_ACCESS_DENIED` and sends the owner to check permissions that were never
  the problem — and MUST NOT offer that advice for a destination that is a
  directory, which the same code reports and no wait frees. The budget MUST be
  the one R13 measured, not a second number chosen for publishes, because a save
  and a publish wait on the same operation against the same lock on the same
  machine; two budgets would be two guesses free to drift apart. There MUST be
  exactly ONE publish entry point, so a caller cannot pick the fail-fast form for
  the work that most needs the wait. An image sequence publishes by renaming a
  directory, and there a held destination IS temporary — the one place the two
  publishes differ. The busy classification MUST use only the codes the running
  platform actually defines for this condition — `ERROR_ACCESS_DENIED` and
  `ERROR_SHARING_VIOLATION` on Windows, none elsewhere — because the same numbers
  mean `EIO` and `EPIPE` on Linux, where waiting cannot free them and the message
  would blame a program that is not there.

- **R-PC1 (portable context)** Each project file MUST optionally hold a
  generated Agent Context (structured data + Markdown + preserved manual notes);
  old projects open unchanged and acquire it on the file boundary. Context MUST
  be derived only from project/source/session data, MUST track the source hash /
  revision, MUST refresh after project changes and MUST NOT rely on a model or
  network. Manual notes MUST survive regeneration.
- **R-PC2 (authoring bundle)** Packaged sources MUST use stable ids and portable
  relative paths, compressed+deduplicated content-addressed blobs and SHA-256
  checksums. The bundle MUST include MotionScene/scripts and dependencies,
  Scene3D documents/models, shaders and animation/keyframe/curve definitions and
  MUST record source→generated-media→clip relationships. Existing renders MUST
  NOT be duplicated automatically. Missing dependencies and unbundled external
  media MUST be explicit in the manifest/CLI; corruption MUST be detectable.
- **R-PC3 (sessions)** Project-scoped Assistant sessions MUST be stored compressed
  in a neutral, OR-owned format without provider credentials, environment
  secrets, hidden model reasoning or assumptions that a provider session can be
  resumed. Importing the same id MUST preserve existing history unless an
  explicit replace is requested.
- **R-PC4 (safety)** Packaging/context/session data MUST preserve project
  content, timeline links, keyframes and media identity; source writes MUST NOT
  auto-regenerate media; opening/extracting MUST NOT execute scripts; file
  writes MUST remain atomic through the existing storage boundary.
## Data model and invariants

- The document is a versioned envelope carrying project identity, instance
  identity, revision, media, timeline and captions.
- The recovery sidecar is a separate file holding a candidate document plus the
  base it was derived from (schema 1: the full base document; schema 2: its
  project id, revision and user-content digest); applying it produces a new
  canonical save, not a mutation of the file in place.
- `ProjectInstanceId` distinguishes two open copies of the same file; a mismatch
  is a conflict signal, not a merge opportunity.
- Save is all-or-nothing: a partially written destination is never observable.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_core` storage | envelope encode/decode, size and format limits, atomic publish |
| `or_core` recovery | sidecar write/read, inspection, apply, discard |
| `or_core` application | dirty state, revision guards, conflict detection |
| Flutter shell | dialogs, dirty guards, autosave timer, recent-project list |

## Errors, cancellation and recovery

- A rejected save names the violated condition (conflict, permission, size,
  format) and leaves both files intact.
- A crash between staging and publish leaves the previous canonical file valid.
- An interrupted recovery write MUST NOT leave a half-applied canonical file.
- A failed relink MUST leave the previous source and every reference intact.

## Performance and resources

- `project-open` and `project-save` MUST stay inside the documented budget in
  `scripts/bench_quality.py` on the named host class, including the per-platform
  overrides for APFS and Windows flush-and-rename costs. These are regression
  guards in debug builds, not release claims.
- Autosave MUST NOT block editing: it writes the sidecar outside the command path
  and MUST NOT hold the host lock while the user types.
- The saved document MUST stay well under the documented 25 MiB repository cap;
  the encoder MUST refuse to create a temporary file for an oversized state.

## Cross-platform behaviour

- macOS and Linux publish through `rename`; Windows publishes through a
  flush-and-rename that costs materially more (measured p50 4.0 / p95 20.7 ms for
  a 256 KiB probe), which is why `command.create` carries a 12 ms ceiling there.
- Atomic-replacement semantics are identical on all release hosts; only the cost
  differs.
- Windows replacement is retried on `ERROR_ACCESS_DENIED` (5) and
  `ERROR_SHARING_VIOLATION` (32) up to five attempts, because a scanner or the
  search indexer opens a freshly written `.orproj` for a few milliseconds on its
  own schedule and `MoveFileExW` refuses while any other handle holds the
  destination. Measured 2026-11-12: one gate run failed a save with "Access is
  denied. (os error 5)" and four reruns were clean. Every other failure is
  reported at once, so a genuinely read-only location still fails immediately
  rather than after a pause.
  **The window is ~36 ms wall, not 40 ms** (measured 2026-11-13 on this host):
  backoff is 2+4+8+16 = 30 ms of sleeping plus about 1.1 ms of five failed
  `MoveFileExW` calls (single call min 0.19 / mean 0.22 / max 0.29 ms). A lock
  released **35.9 ms** after the save starts already loses the save, and the
  empirical boundary over 72 trials is `MAX_SUCCESS_OFFSET_MS=34.03` against
  `MIN_FAILURE_OFFSET_MS=35.98`. Any test that calibrates to "40 ms" is wrong by
  about 4 ms and will flake at the edge.
  **The window is sufficient when the destination is the only thing contending.**
  Against a real
  adversarial holder it passes with margin: with Defender's on-access scan on the
  destination, the longest observed un-replaceable stretch was **5.25 ms** over 6
  rounds, and 5 000 unattended write-and-replace cycles produced **zero**
  failures — about 6.5x margin against the 34 ms ceiling.
  **That evidence covers a contended destination, not a contended machine.** On
  2026-11-16 a full `cargo test --workspace` on Windows failed
  `sequence_settings_use_generic_application_requests_over_ipc_v1` with
  `Remote(DestinationBusy)`, while eight isolated re-runs of the same test were
  clean. Under a whole-suite run many binaries write project files at once, so a
  scanner's burst is longer than one file's worth — the ~36 ms window was sized for
  one file's scan and is the wrong measurement for a loaded machine. The retry
  budget is now **eight attempts, 5+10+20+40+64+64+64 = 267 ms of backoff**, still
  bounded below 400 ms so a genuinely locked file reports rather than hangs.
  **A save that does not contend pays nothing**: the backoff only runs after a
  failed `MoveFileExW`, so the normal path is unchanged. The wider tail buys the
  loaded case at the price of a longer stall only when the file is really locked,
  and a lost save costs the person their edit while a 267 ms stall costs them a
  moment.
  **A destination that stays busy is reported as such.** When the retries are
  exhausted the storage layer returns a distinct busy state, not the raw Windows
  code, because `ERROR_ACCESS_DENIED` reads "Access is denied" and sends the user
  to look at permissions that were never the problem. Every surface that can show
  the failure maps it to "the project file is open in another program; close it
  and save again": the in-process GUI, and — via a dedicated IPC code rather than
  the generic server-state error, which was actively wrong — the `or` CLI over
  `--attach`. Prove atomicity and preservation with: the original file still
  opens and keeps its SHA-256 after every failed save, no temporary sibling is
  left behind, and concurrent readers never observe a torn file (measured 24 198
  reads over 60 saves with 15 contended, zero torn, zero undecodable).
- Android SAF rebind exists and is not a release target; its recovery behaviour is
  `UNVERIFIED` on a physical device.

## Acceptance criteria

- **AC1** Create → edit → save → close → reopen reproduces the edited state exactly.
- **AC2** A failed save leaves the previous file unchanged and removes its
  temporary sibling.
- **AC3** An autosaved checkpoint is inspectable, applicable and discardable, and
  applying it produces a valid canonical save.
- **AC4** Closing with unsaved changes is refused until confirmed.
- **AC5** A stale-base save is rejected as a conflict and changes nothing.
- **AC6** A project whose source is missing opens, shows the source offline, and
  probes nothing during open.
- **AC7** A v1 file loads and saves at the current schema; an unknown future
  version is rejected.
- **AC8** Relink preserves the `MediaId` and every timeline reference, and undo
  restores the old source.
- **AC9** An oversized or malformed file is rejected before any destination is
  created.
- **AC10** A host shutdown with a dirty project preserves the recovery checkpoint.
- **AC12** A publish survives a destination held for seconds: the shipped
  publish spends the budget R13 measured (not zero, and not a second number), a
  lock that lets go after two refusals publishes the file, an exhausted budget
  reports `DESTINATION_BUSY` with a sentence that names the lock and not a
  project the export never touched, a permanent failure is attempted exactly
  once, and a directory destination is reported as a replace failure rather than
  given advice waiting cannot satisfy. A finished export that could not be
  published because a program held the old file MUST NOT report a permission
  problem.
- **AC11** A save survives a destination held for seconds: the outlast budget is
  at least twice the measured 3.688 s stall, an attempt that succeeds after two
  refusals lands, an exhausted budget reports `DESTINATION_BUSY`, a base that
  moved during the wait reports `PROJECT_FILE_CHANGED` from the first check
  instead of overwriting, and a permanent failure is attempted exactly once. On
  the app surface the word "Saving…" is absent immediately after the save is
  asked for and present once it has lasted past the notice delay.
- **AC14** A save that announces itself slowly stops announcing when the window
  it announced in goes away: the notice is a timer, and a timer that outlives the
  widget holding its callback is reported by the test binding as "a Timer is
  still pending even after the widget tree was disposed".
- **AC15** A refusal a person can act on is reported as the same sentence on
  every surface: a code the app has wording for (`DESTINATION_BUSY`,
  `DESTINATION_EXISTS`, `PROJECT_FILE_CHANGED`, `RECOVERY_REQUIRED`,
  `LOCAL_IPC_ERROR`) MUST read that wording whichever button produced it, rather
  than the raw engine text on the ones that pass the code through inline. A
  sentence that exists and is unreachable from the button that produces the
  failure is the same defect as no sentence at all. A code the mapper has wording
  for MUST NOT also carry wording written beside it: a path that needs MORE than
  the sentence (the close path says the project stays open) composes it around
  the mapper's text rather than repeating it, because two copies of one sentence
  is how `PROJECT_FILE_CHANGED` came to read two ways.
- **AC16** The rule covers the EXPORT refusals too, and covers all of them rather
  than the one that was noticed: every error code the export bridge can return MUST
  have wording in one table (`exportRefusalSentence`), and every surface that shows
  an export failure MUST read that table rather than the engine's message. The
  engine's strings are written for a log — `add timed timeline content before
  exporting` addresses whoever composed the programme, not whoever is exporting it —
  so preferring one over the table is the defect, not the fallback. A code the table
  does not know MUST still fall through to the engine's message and MUST be
  distinguishable from a mapped one, so a new code is visible rather than silent. The
  job centre and the export panel are two surfaces for one refusal and MUST NOT
  disagree.

- **R15** A clip's CONTENT MUST be written through a frozen mirror of its own, not
  through the live `ClipContent` type. The live type is a closed enum whose reader
  denies unknown fields, so reusing it would make every added clip kind a format
  change that an older build reports as a damaged file — the same defect an effect
  row had before it became a keyed map (R3ao). The mirror MUST be written out rather
  than derived, MUST duplicate the format predicates rather than import the live
  type's notion of "the default" (otherwise moving what the domain calls default
  silently moves what the file omits), and MUST be held to the live type by two
  lanes: one comparing the encoded value of every variant with every field set to a
  non-default, and one proving that a clip kind this build lacks reads as a NEWER
  WRITER's file rather than as damage. This is the prerequisite for any clip kind
  added later, a compound/nested sequence above all.

- **R16** A shader a person wrote MUST be held by the DOCUMENT, once, by id, rather
  than copied into each clip that uses it — a shader may be used by several clips, and
  a copy per clip would let two clips drift apart while claiming to share one look.
  The document MUST store the source as text and MUST NOT judge whether it is valid
  WGSL: the checker lives in `or_render`, which this crate may not depend on
  (`scripts/check_or_core_deps.py`), so putting the front end here would install a
  compiler in the data layer. What the document MUST judge is what it can see without
  one — a non-empty trimmed name within `MAX_SHADER_NAME_BYTES`, a non-empty source
  within `MAX_SHADER_SOURCE_BYTES`, no two shaders under one id, and no more than
  `MAX_HELD_SHADERS` — checked where a project is WRITTEN as well as where it is read,
  because a file this build produces must be a file this build accepts. The file
  version MUST move so that a build which predates shaders reports "not supported"
  rather than "damaged", and a project holding none MUST write no `shaders` key at
  all, so an ordinary project reserialises as it did.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/tests/project_storage.rs::saves_and_loads_canonical_state_without_runtime_session_history`, `::application_timeline_commands_save_reopen_exactly_and_do_not_persist_history`; `scripts/ui_scenarios/save-reopen.json`, `reopen-twice.json` | integration + journey |
| R2 | `crates/or_core/src/project_storage.rs::a_busy_destination_is_retried_but_a_permanent_failure_is_not`, `::the_replace_retry_window_outlasts_another_process_and_still_ends` (asserts the measured 267 ms of backoff, that it outlasts a burst, and that it still ends below 400 ms), `::an_exhausted_sharing_violation_names_the_real_cause` (the busy variant's message names the cause and does not say "denied"; the permanent variant keeps the OS detail) | unit |
| AC2, AC9 | `crates/or_core/tests/project_storage.rs::failed_replacement_preserves_destination_and_removes_the_temporary_sibling`, `::rejects_oversized_encoded_state_before_creating_a_temporary_file`, `::rejects_files_over_the_limit_before_decoding_them`, `::rejects_missing_files_and_does_not_create_missing_parent_directories` | integration |
| R2a | `crates/or_core/src/project_file_session.rs::undoing_back_to_the_saved_content_is_not_unsaved_work`; `crates/or_cli/tests/semantic_cli.rs::attached_media_commands_share_history_and_wait_for_explicit_save`; `scripts/ui_scenarios/undo-to-saved.json` | unit + integration + UI |
| R15 | `crates/or_core/src/project_document.rs::the_durable_content_mirror_still_matches_the_live_type` (one arm per variant, every field set to a NON-default, because a comparison over defaults cannot see a rename — the settings lane learned that on 2026-11-17 when `#[serde(rename = "…_v2")]` left it green), `::a_clip_kind_a_newer_writer_added_reads_as_a_newer_writer` (a real encoded project patched to say `"type": "compound"` reports `UnknownNamedValue` naming the kind). **Proven red**: renaming the mirror's `text` key to `words` reports `the durable content mirror drifted from the live type` | unit |
| AC3 | `crates/or_core/src/project_file_session.rs::a_save_removes_the_snapshot_it_supersedes`, `::explicit_save_promotes_its_autosaved_snapshot_to_the_canonical_project`, `::explicit_save_promotes_newer_live_state_over_its_own_autosave_checkpoint`, `::a_save_leaves_a_checkpoint_it_never_wrote_alone`, `::stale_recovery_allows_open_and_save_without_sidecar_cleanup`; `scripts/ui_scenarios/autosave-checkpoint.json`, `recovery-apply.json`, `recovery-discard.json`; `crates/or_core/tests/project_recovery.rs::no_sidecar_inspects_none_and_apply_is_controlled`, `::valid_checkpoint_inspects_candidate_with_metadata_and_recovered_document`, `::dirty_timeline_commands_round_trip_through_recovery_snapshot_and_apply`, `::schema_v2_checkpoint_stores_one_document_and_reads_back_as_a_candidate`, `::schema_v2_checkpoint_with_a_different_base_digest_is_a_changed_lineage_conflict`, `::schema_v1_sidecar_with_both_documents_still_reads_and_applies`; `crates/or_core/src/project_file_session.rs::repeated_autosave_after_base_moved_writes_one_salvage_copy`, `::salvage_copies_are_pruned_to_the_newest_quota_without_touching_others`; `apps/or_app/test/project_recovery_test.dart`, `apps/or_app/test/autosave_controller_test.dart` | integration + widget |
| AC4, AC10 | `crates/or_ipc/tests/live_host.rs::dirty_host_refuses_implicit_shutdown_and_teardown_preserves_recovery_checkpoint`, `::explicit_session_discard_removes_its_checkpoint_before_shutdown`; `apps/or_app/test/widget_test.dart` | integration + widget |
| AC5 | `crates/or_ipc/tests/live_host.rs::revision_conflicts_reach_the_direct_host_without_automatic_retry` | integration |
| AC6 | `crates/or_core/tests/project_storage.rs` (open validates URIs without probing) | integration |
| AC7 | `crates/or_core/tests/project_recovery.rs::recovery_v1_preserves_typed_text_clips_through_a_current_schema_snapshot_and_apply`, `::recovery_v1_sidecar_still_reads_nested_v1_projects_and_applies_at_the_current_schema`, `::recovery_v3_snapshot_inspects_applies_and_reloads_timeline_at_the_current_schema_without_revision_change` | integration |
| AC8 | `crates/or_core/src/application/tests/media.rs` (relink keeps identity and references) | unit |
| R14 | `crates/or_core/src/project_storage.rs::the_shipped_publish_spends_the_measured_budget` (drives the real entry point, so a call site passing `Duration::ZERO` is caught — a lane that only drove the loop passed while the shipped publish had stopped waiting), `::a_publish_outlasts_a_destination_another_program_holds`, `::a_publish_that_never_lands_names_the_lock` (the class is `DestinationBusy` and the sentence does not say "project file"), `::a_publish_failure_that_waiting_cannot_fix_is_reported_at_once`, `::a_publish_over_a_directory_is_not_called_a_busy_file`, `::a_publish_is_given_a_budget_that_beats_the_measured_stall` | unit |
| AC12 | `crates/or_core/src/project_storage.rs::the_busy_codes_belong_to_this_platform` (both arms under `cfg`, because the predicate's own doc claimed a platform behaviour its body did not have), `::the_shipped_publish_spends_the_measured_budget`, `::a_publish_outlasts_a_destination_another_program_holds`, `::a_publish_that_never_lands_names_the_lock`, `::a_publish_failure_that_waiting_cannot_fix_is_reported_at_once`, `::a_publish_over_a_directory_is_not_called_a_busy_file`, `::a_publish_is_given_a_budget_that_beats_the_measured_stall` | unit |
| AC11 | `crates/or_core/src/project_file_session.rs::a_save_outlasts_a_destination_that_stayed_busy_for_seconds` (asserts the budget is at least twice the measured 3.688 s and that the third attempt lands), `::a_destination_that_never_lets_go_is_reported_as_busy`, `::a_busy_wait_that_uncovers_a_newer_file_refuses_instead_of_overwriting` (the base check runs before another attempt), `::a_permanent_failure_is_not_retried_by_the_outlast`; `apps/or_app/test/widget_test.dart::a save that outlasts a lock says it is still saving`; `apps/or_app/test/project_error_message_test.dart` (the busy sentence names the lock and the next step) | unit + widget |
| AC15 | `apps/or_app/test/project_error_message_test.dart::one code has one sentence, whoever asks` (the fuller wording, and the shorter one asserted absent); `apps/or_app/test/widget_test.dart::a save whose destination stayed locked says so` (saves over a busy destination and asserts the "locked by another program … save again" sentence appears — red before the save path consulted the mapper and green after), `apps/or_app/test/project_error_message_test.dart` | widget + unit |
| R16 | `crates/or_core/src/project_document.rs::a_shader_keeps_its_source_across_a_save_and_a_load` (the source and trimmed name survive, the file says `"schema_version": 16`, a project with no shader writes no key), `::a_shader_the_document_cannot_hold_is_refused_rather_than_stored` (blank name, oversized name, blank source and oversized source are refused; a source that is NOT WGSL is stored, because this layer does not own a shader compiler; two shaders under one id are refused at the encoder). **Proven red** by making the encoder's id check a no-op: the duplicate-id case encoded both rows under one id | unit |
| AC16 | `apps/or_app/test/export_flow_test.dart::every refusal code the bridge returns reads as a sentence` (all seventeen codes, asserting both the sentence and that the engine text did not win) and `apps/or_app/test/job_center_test.dart::one code reads the same in the centre and the panel` (the centre and the panel print one sentence, and an unknown code maps to null). **Proven red twice**: without the `EXPORT_EMPTY_TIMELINE` entry the panel reports `Expected: 'There is nothing to export yet — …' / Actual: 'the engine sentence this code used to show'`, and the centre lane reports `Expected: not null / the table must know this code` | widget + unit |
| AC14 | `apps/or_app/test/widget_test.dart::a pending save notice does not outlive the shell` (saves with the notice armed, disposes the tree, and relies on the binding's pending-timer check — which FAILED before the `dispose` cancel and passes after) | widget |
| AC1, AC3 end to end | `scripts/ui_scenarios/save-reopen.json`, `scripts/ui_scenarios/autosave-checkpoint.json` | journey |

## Non-goals and rejected alternatives

- Deferred: pinned/archived project organisation, snapshots and version history,
  project consolidation, bulk offline relink, workspace presets, and clean-machine
  install/upgrade/uninstall verification.
- Writing the canonical file on a timer was rejected: an autosave that overwrites
  the canonical file turns a model bug into data loss and makes "save" meaningless.
- Applying the recovery checkpoint automatically on open was rejected: only the
  user can judge whether the recovered state is the one they want.
- Merging two divergent copies of a project was rejected; the contract is
  conflict-and-resolve, not merge.

## Open decisions

- Whether history (undo stack) should ever be persisted is undecided and currently
  answered "no" by R12.
- Clean-machine install/upgrade/uninstall continuity is not verified on any host;
  it needs a dedicated machine or a disposable VM.

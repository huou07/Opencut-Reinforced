# Specification — System invariants

Status: READY
Last reviewed: 2026-11-11

Scope: the contracts every subsystem inherits — who owns state, how state
changes, what may never mutate, how clients share one session, how media objects
are validated, and where module boundaries sit. Per-capability behaviour is in
`docs/specs/features/` and `docs/specs/components/`; a subsystem that needs to
deviate from an invariant here is a contract change, not a local choice.

Owning documents: [architecture/system-overview.md](../../architecture/system-overview.md),
[control-plane.md](../../architecture/control-plane.md),
[realtime-plane.md](../../architecture/realtime-plane.md),
[project-format.md](../../architecture/project-format.md),
[security-boundaries.md](../../architecture/security-boundaries.md).
Implementation: `crates/or_core/`, `crates/or_ipc/`, `crates/or_app_bridge/`,
`crates/or_cli/`.

## Purpose

One process may run a UI, a CLI, agents over IPC, a renderer, decoders and a job
pool at the same time. Without a single owner for editable state and a single
mutation path, two clients silently overwrite each other and the product loses
the user's work. These invariants exist so that every feature can be reasoned
about locally: whatever a feature does, it cannot break any rule below.

## Requirements

### State ownership and mutation

- **R1** Exactly one component owns canonical project state. It is Rust
  (`or_core`). Flutter, the CLI, agents, renderers, decoders, jobs and AI workers
  MUST NOT write the project document directly.
- **R2** Every mutation MUST travel the validated command path: identity and
  expected revision checked → applied → `ChangeSet` → one history entry →
  revision + 1 → events → clients refresh through queries.
- **R3** One successful mutating command MUST increment the revision exactly
  once. A rejected command, a failed command and any read MUST increment nothing
  and MUST leave state unchanged.
- **R4** A command carrying a stale revision MUST be rejected before it changes
  anything, so the client can re-query and revalidate. There is no automatic
  retry that hides the conflict.
- **R5** Undo and redo are themselves canonical mutations and MUST increment the
  revision. A transaction groups several commands; a failure inside it MUST roll
  the whole group back.
- **R6** Runtime requests MUST NOT mutate the project or increment the revision.
  This covers queries, preview rendering, playback, seeking, exports, MotionScene
  materialisation and transcription. They may produce artifacts and proposals,
  which enter state only through ordinary commands.
- **R7** Export, materialisation and transcription handlers are optional host
  capabilities. A host without them MUST answer with an explicit unavailable
  error rather than silently accepting the request.

### Sessions and transport

- **R8** The application bridge, the IPC server and `or mcp` MUST share one
  session: one `ProjectFileSession`, no second copy of the project, no divergent
  history.
- **R9** The local transport (protocol v1) MUST remain local-only: Unix-domain
  sockets on macOS/Linux, named pipes on Windows; four-byte big-endian length
  prefix; 1 MiB request limit; versioned JSON envelopes; per-server random
  authentication token carried in an explicit endpoint descriptor. No TCP, HTTP,
  WebSocket or network fallback may exist.
- **R10** Runtime directories, sockets, descriptors and pipes MUST be owner-only.
  On Windows this means protected owner-only DACLs and a client identity that
  rejects remote callers. The server MUST NOT accept arbitrary paths or shell
  commands.
- **R11** One request per connection, one live session per project. A second
  server MUST NOT open a project another host already owns. The connection MUST
  also be bounded in time: a client that connects and sends no frame is dropped
  at the handshake deadline on every platform, and no idle connection may hold a
  worker or a transport instance for the life of the host.
- **R12** Paginated queries MUST stay well under the 1 MiB frame limit; a client
  fetches the next page explicitly rather than requesting a whole timeline.

### Frames and real-time work

- **R13** Per-frame pixels, full-rate frame bytes and raw OS/GPU handles MUST NOT
  travel through Dart objects, IPC, project state or cache identity.
- **R14** Every frame handed out MUST have an explicit owner with a bounded
  lifetime (`FrameLease`), released by a native callback or completion fence. The
  platform adapter keeps a bounded latest-frame mailbox and rejects frames from a
  stale generation or project revision.
- **R15** Dropping an obsolete preview frame is normal behaviour and MUST NOT be
  reported as an error.
- **R16** Bounded queues, a bounded in-flight frame count and separate render,
  audio and decode budgets MUST exist. Capability selection is by measured
  capability with a software fallback; a hardware path MUST NOT be assumed faster
  or available.

### Persistence

- **R17** The canonical file is a versioned `.orproj` document. Save MUST be
  explicit, atomic, and guarded by an exact-base check so a concurrent writer
  cannot silently clobber a newer file. A failed replacement MUST preserve the
  destination and remove its temporary sibling.
- **R18** A dirty project may update a recovery sidecar; autosave MUST NOT
  overwrite the canonical file. Recovery inspection, apply and discard MUST be
  explicit user actions.
- **R19** Opening a project MUST NOT probe media sources, and a source that is
  offline MUST NOT make the project unopenable.
- **R20** Migrations run on open. A stored older schema MUST load; an unknown
  future version MUST be rejected with a typed error rather than half-read.

### Module boundaries

- **R21** `or_core` MUST NOT depend on GPU, media, audio, text-shaping,
  scripting or AI-runtime layers. Checked by
  `scripts/check_or_core_deps.py`.
- **R22** Client-facing behaviour MUST come from one shared implementation. Only
  the platform seam may branch per operating system; a feature MUST NOT be
  reimplemented per platform.

## Errors, cancellation and recovery

- A rejected command returns a typed error and changes nothing; the client is
  expected to re-query.
- A cancelled job cleans its staging area and preserves an existing destination.
- A crash leaves the recovery sidecar intact; the next open offers inspection.
- Transport failures are typed per request; a wrong token, an external disk change
  and a newer recovery checkpoint are each protected cases.

## Performance and resources

- Command, project-open, project-save, render-frame and queue-priority budgets are
  enforced by `scripts/bench_quality.py` on its named host class; the rows, their
  workstations and their per-platform overrides are the contract. They are
  regression guards for OR's own code in debug builds, not release throughput
  claims.
- The 1 MiB transport frame and the bounded page sizes are correctness limits, not
  tuning knobs.

## Cross-platform behaviour

macOS, Linux and Windows are release targets and share R1–R22. Storage,
permissions and transport primitives differ per platform and are documented in
[architecture/platforms.md](../../architecture/platforms.md); the invariants do
not. Android code stays in the tree but is not a release target and is not built
in CI, so any Android claim is scoped as unverified.

## Acceptance criteria

- **AC1** A mutating command increments the revision exactly once; a failed or
  stale command increments nothing and changes nothing.
- **AC2** Undo and redo increment the revision and restore the previous state.
- **AC3** An export, a motion materialisation or a transcription changes neither
  state nor revision.
- **AC4** A CLI attached over IPC and the in-app bridge observe one history, one
  save and one event order.
- **AC5** A save over an existing file replaces it atomically; a failed
  replacement leaves the destination intact and no temporary sibling behind.
- **AC6** A project whose media is missing still opens, and opening probes
  nothing.
- **AC7** A newer-version project file is rejected; an older one migrates on open.
- **AC8** `check_or_core_deps.py` passes.
- **AC9** A wrong IPC token, an external disk change and a newer recovery
  checkpoint each fail closed.
- **AC10** Commands on a 200-clip project stay inside the documented budget.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| R11 | `crates/or_ipc/src/windows.rs::a_client_that_says_nothing_is_dropped_at_the_handshake_deadline` (named-pipe read deadline); the same bound on Unix is `HANDSHAKE_READ_TIMEOUT` in `crates/or_ipc/src/server.rs` | unit (Windows-only for the pipe path) |
| AC1, AC2 | `crates/or_core/src/application/tests/{history,clips,trim}.rs`; `crates/or_ipc/tests/live_host.rs::revision_conflicts_reach_the_direct_host_without_automatic_retry` | unit + integration |
| AC3 | `crates/or_ipc/tests/live_host.rs::motion_materialisation_is_a_runtime_request_that_never_moves_the_revision`, `::export_job_requests_share_the_live_application_and_ipc_route_without_mutation` | integration |
| AC4 | `crates/or_ipc/tests/live_host.rs::direct_access_and_attached_ipc_share_one_session_history_save_and_events`, `crates/or_cli/tests/{commands,semantic_cli}.rs` | integration |
| AC5 | `crates/or_core/tests/project_storage.rs::atomically_replaces_an_existing_project_file`, `::failed_replacement_preserves_destination_and_removes_the_temporary_sibling` | integration |
| AC6 | `crates/or_core/tests/project_storage.rs::saves_and_loads_canonical_state_without_runtime_session_history`, `crates/or_cli/tests/commands.rs` | integration |
| AC7 | `crates/or_core/tests/project_recovery.rs` (v1/v2/v3 snapshots apply at the current schema), `crates/or_core/tests/project_storage.rs::rejects_invalid_utf8_and_invalid_project_codec_data` | integration |
| AC8 | `python3 scripts/check_or_core_deps.py` | gate |
| AC9 | `crates/or_ipc/tests/local_transport.rs::wrong_token_external_disk_change_and_new_recovery_are_protected`, `::existing_descriptor_path_is_never_overwritten`; `crates/or_ipc/tests/live_host.rs::dirty_host_refuses_implicit_shutdown_and_teardown_preserves_recovery_checkpoint` | integration |
| AC10 | `python3 scripts/bench_quality.py` (`command.*`, `project-open`, `project-save` rows) | gate |

## Non-goals and rejected alternatives

- No second editing engine, service, database, orchestration layer or agent
  hierarchy. A significant hard-to-reverse change of this shape needs an ADR under
  `docs/adr/` with measured evidence.
- No network transport: an HTTP or WebSocket surface would widen the trust
  boundary without a product need.
- Whole-document snapshots in the media history were replaced by storing the item
  and its insertion index, because snapshotting scaled with project size.
- Sharing a GPU surface directly with the encoder is refused while wgpu external
  texture support is absent; export reads back planes instead.

## Open decisions

- Whether an export runtime should exist on a headless `or session serve` host is
  undecided; today a CLI export must attach to the app.
- The transport isolates against other OS users, not against malicious code
  running as the same user. Raising that guarantee is an open question, not a
  current claim.

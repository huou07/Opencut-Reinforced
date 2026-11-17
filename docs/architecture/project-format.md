# `.orproj` Project Format

Last reviewed: 2026-11-01

Type: reference contract for the on-disk project file, for contributors and for
tooling that reads or validates it.

Not the source of truth for the internal domain model or migration
implementation; those live in `crates/or_core/src/project_document.rs`.

## Status and stability

OR is pre-MVP. The format is **not** a stable public interchange format and no
compatibility promise is made yet.

What is guaranteed today:

- Every version ever written is readable through explicit migrations; opening a
  v1 project in the current application works.
- Writing always produces the current version. There is no downgrade path and no
  "save as older version".
- An unknown future `schema_version` is rejected rather than guessed at, because
  silently misreading a project risks data loss.
- **The version must move whenever an added field would make an older build refuse
  the file.** Clip settings are serialised with `deny_unknown_fields`, so a new
  field is a new version even though the payload shape is otherwise unchanged.
  Leaving the number behind means the older build answers "schema version N data
  is invalid", which reads as a damaged file rather than an older build; moving it
  makes the same build answer "schema version N+1 is not supported", which is true
  and actionable. Version 12 exists for exactly this reason: the compositing
  rounds added `blend`, `mask`, `chroma_key`, `curves`, `wheels`, `lut` and
  `adjustment` while the envelope still said 11.
- The version identifies **which build wrote the file**, not a different structure
  to migrate between. Version 12's payload is version 11's, because every field
  the compositing rounds added is `serde(default)` and therefore absent from files
  that predate it. A future version that needs a real shape change adds a new
  payload type beside `ProjectFileV12`, as the earlier versions already do.

## Envelope

UTF-8 JSON:

```json
{
  "format": "opencut-reinforced-project",
  "schema_version": 12,
  "project": {
    "id": "01234567-89ab-4def-8123-456789abcdef",
    "revision": 0,
    "name": "Example Project"
  }
}
```

| Field | Type | Meaning |
|---|---|---|
| `format` | string | Always `opencut-reinforced-project` |
| `schema_version` | integer | Document layout version; current **12** |
| `project` | object | Project identity and revision |

The authoritative constant is `CURRENT_PROJECT_SCHEMA_VERSION` in
`crates/or_core/src/project_document.rs`; this document changes in the same
commit that changes it.

## Version history

| Version | Change |
|---|---|
| 1 | Initial envelope: id, revision, name |
| 2 | Persistent media library references |
| 3 | Timeline domain: tracks and clips |
| 4 | Markers and snap schema |
| 5 | Text/caption clip types |
| 6 | Transform, crop, opacity and formatting on clips |
| 7 | Strict `FileUri` / `AndroidSafDocumentUri` source identities |
| 8 | Exact rational `playback_rate` on media clips; absent legacy values mean 1× |
| 9 | Optional sequence canvas (`width`/`height`) beside the sequence frame rate, so preview and export share one composition shape |
| 10 | Optional `noise_reduction_decibels` on a clip's audio settings; absent means 0, so every version 9 file opens unchanged |
| 11 | Optional `audio` block on a clip's visual settings, so a video clip's own soundtrack carries gain, pan, fades and noise reduction; absent means defaults, so every version 9 and 10 file opens unchanged |
| 12 | `blend`, `mask`, `chroma_key`, `curves`, `wheels`, `lut` and `adjustment` on a clip's visual settings. Payload is version 11's — every added field is optional — and the number moved because `deny_unknown_fields` means an older build would otherwise report the file as damaged |

The codec and migration tests are the authority; if this table and those tests
disagree, the tests are right.

**A type change is not a version change.** Version 12's clip `settings` were typed
as the live `ClipSettings`; they are now written through `DurableClipSettings`, a
frozen mirror of it. The bytes are identical — that is what makes it safe to ship
under the same version number — and
`crates/or_core/tests/project_settings_roundtrip.rs` proves it against every real
project on the host, not just a fixture. From here on, editing `DurableClipSettings`
*is* editing the format and needs a version and a migration; editing `ClipSettings`
is a domain change that the mirror's drift lane will refuse until somebody decides
which of the two they meant.

## Invariants a reader must preserve

1. **`revision` is monotonic and meaningful.** It is the optimistic-concurrency
   base for exact-base save. Rewriting it breaks dirty-state protection and
   conflict detection.
2. **Time is exact rational, not float.** Converting timeline positions through
   binary floating point loses time and breaks exact-edge trim and split.
3. **Reads validate, they do not resolve.** Opening a project validates stored
   media URIs but never opens or probes the referenced files. A missing source is
   a relink problem, not a load failure.
4. **Snapshots and recovery are separate.** Recovery data has its own envelope
   and version (`CURRENT_RECOVERY_SCHEMA_VERSION`) and is never written back as a
   project.
5. **Playback rate maps exact source and timeline time.** `playback_rate` is the
   exact number of source-time units consumed per timeline-time unit, bounded to
   1/16×–16×, and `source_range.duration == timeline_duration × playback_rate`.

## Writing a project safely

Do not hand-edit `.orproj` files to change project state. Use the application
command path (UI, CLI or agent API): it validates, computes the change set,
increments `revision` and records history. A file written outside that path is
not a valid edit because in-memory history and revision will not match disk.

For scripted inspection, read the file and treat every field as untrusted.

## Related

- [control-plane.md](control-plane.md) — the only valid write path
- [system-overview.md](system-overview.md)

## A workspace above the project

A project file is one project. A **workspace** is the folder above it: a
`workspace.json` manifest naming the groups, the project files and the branch
lineage. The format is versioned (`CURRENT_WORKSPACE_SCHEMA_VERSION`) with its own
`format` marker, exactly like the project envelope, so a newer file says "not
supported" rather than "damaged".

```text
OR-Workspace/
  workspace.json                     manifest: identity, groups, projects
  groups/
    geometry-series/
      group.json                     optional group metadata
      shared-assets/                 referenced by relative path
      projects/
        master/project.orproj
        portrait/project.orproj      forked from master at revision 7
      exports/
```

Four rules, each enforced in `crates/or_core/src/workspace.rs`:

1. **Every stored path is relative to the manifest.** An absolute path or a `..`
   component is refused when the workspace is written and again when it is read,
   because a workspace whose meaning changed when it moved would not be portable.
2. **A project may not be claimed twice.** Duplicate identities and duplicate
   paths (compared case-insensitively, since macOS and Windows treat them so) are
   refused, because one of the two would be unreachable.
3. **A recorded identity is not a source of truth.** The manifest stores each
   project's `ProjectId` so a workspace can be listed without opening every file.
   `scan_workspace` re-reads the files and reports a recorded identity that
   disagrees, a project that is missing, and a project that will not decode —
   reporting all of them rather than stopping at the first.
4. **A branch is a content fork, not a git branch.** `forked_from` records the
   parent project and the revision the branch parted at. Two branches from one
   master are two independent files; neither can write the other, and no merge
   exists. Updating a shared asset never rewrites a project that referenced the
   previous version — propagation is a decision, not a side effect.

The manifest is written atomically through a temporary sibling
(`save_workspace`), because it is the list of every project: a half-written one
loses the workspace's memory of what it holds even when every project file is
intact.

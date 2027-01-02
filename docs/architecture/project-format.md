# `.orproj` Project Format

Last reviewed: 2026-12-22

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
- **An optional field can still need a version number, when keeping the number
  would lose it.** Version 13's `asset_id` is `serde(default)` and an older build
  would read the file without complaint — and then write it back without the field.
  Silence is the failure mode here, not a refusal, which is why 13 exists despite
  the field being optional. The two reasons are worth keeping apart: 12 moved
  because an older build would have called the file damaged, 13 because it would
  have quietly deleted a fact.
- The version identifies **which build wrote the file**, not a different structure
  to migrate between. Versions 12 and 13 have version 11's payload, because every
  field those rounds added is `serde(default)` and therefore absent from files that
  predate it. A future version that needs a real shape change adds a new payload
  type beside `ProjectFileV13`, as the earlier versions already do.

## Envelope

UTF-8 JSON:

```json
{
  "format": "opencut-reinforced-project",
  "schema_version": 21,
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
| `schema_version` | integer | Document layout version; current **22** |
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
| 13 | An optional `asset_id` on a media item, naming the bundled catalogue entry whose bytes the file is. Payload is version 11's; the number moved for a different reason from 12 — not `deny_unknown_fields` (the field is `serde(default)`) but **silent loss**: an older build would accept the file and drop the field at its first save, so the credit a licence requires would vanish with no message. `MediaItem::validate()` refuses an id this build cannot resolve, and `or assets credits --project` reads it |
| 14 | Effect controls become a keyed map; version 13 and older rows are read and migrated. The version also makes a build that cannot read the map refuse the file rather than call it damaged |
| 15 | Held sequences for compound clips (`sequences` on the project), so one project can hold nested timelines |
| 16 | Author-written shaders (`shaders` on the project), omitted when empty |
| 17 | A layer can name a held shader; the payload shape is version 16's, and the version records the new clip field so a version 16 build refuses the file instead of calling it damaged |
| 18 | Live 3D scene media sources (`MediaSourceRef::Scene3d`): a media item whose source is a validated `or.scene3d/1` document stored in the project. Its model references are relative paths copied beside the project |
| 19 | Optional `background_removal` on a clip's visual settings: model id, edge shift and feather, absent when unused. The payload is version 18's plus that optional field; the bump prevents a version 18 build from silently dropping the matte |
| 20 | Optional project-level `ai_generation` settings (`width`, `height`, exact rational `frame_rate`) and optional `generation` metadata on a media item (`kind`, optional `source`, actual `width`/`height`/`frame_rate`, and the `settings` snapshot used). Payload is version 19's plus those optional fields; absent fields open unchanged and keep the effective default 1920×1080 at 30/1 fps |
| 21 | Optional portable project metadata: `agent_context` (structured data + Markdown + preserved manual notes + source hash), `authoring_bundle` (compressed content-addressed source blobs, manifest, relationships, missing dependencies, unbundled media), and the compressed neutral `assistant_sessions` archive. Payload is version 20's plus those optional fields; versions 1–20 open unchanged and are synced at the file boundary when opened or saved |
| 22 | Compact, non-duplicating layout: the file is one compact JSON header line followed by a binary blob store (`zlib` streams or raw bytes for incompressible sources — no base64 layer, no re-compression of MP3/JPG/GLB/MP4); derived `agent_context` is not stored (only `agent_context_derived` and authored `agent_context_notes` are, and the context is rebuilt on decode), a `scene3d` bundle source whose bytes equal the inline `media[].source.scene` and the derived `sources/animation/timeline.json` source are not written (re-derived in memory on decode), and project-owned media above 2 MiB is not embedded (it travels in the project's `media/` folder and is re-added by `sync_portable_data` on open). Schema 1–21 files and recovery v1/v2 sidecars read unchanged |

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

### Live 3D scene media (v18), background removal (v19), AI generation settings (v20) and portable context (v21)

A scene media item's source is the whole `or.scene3d/1` JSON document, bounded to
1 MiB and validated on read; it is rendered natively by `or_render`, never as a
baked clip. Relative model paths stay beside the project directory (the scene's
`3d add`/`3d update` commands copy dependencies there), and a missing model is a
render-time refusal, not an unreadable project. Background removal is an optional clip visual setting (`model_id`,
`edge_shift_basis_points`, `feather_basis_points`).

Version 20 adds optional project `ai_generation` settings (`width`, `height`,
exact rational `frame_rate`; width and height are 16–4096) and optional `generation`
metadata on a media item (`kind`, optional `source`, the actual `width`, `height`
and `frame_rate`, and the `settings` snapshot used for the generation). A
version-18 or version-19 project opens and rewrites as version 20 with both
fields absent, keeps the effective default 1920×1080 at 30/1 fps, and does not
re-render or alter any existing generated asset. The project settings are
independent of the sequence export canvas/rate and of preview settings: changing
one never edits another. Media generation metadata is only written by an explicit
import/generation path, is validated on decode, and never changes a timeline clip,
keyframe or media link.

Version 21 adds three optional durable fields, all absent from older files:

- `agent_context`: `{format, schema_version, generated_revision, source_hash,
  manual_notes, data, markdown}`. `data` is the structured project outline
  (scenes, clips, sources, shaders, session summaries, open items, unbundled
  media); `markdown` is the same answer for a person/agent. `manual_notes` is
  authored text preserved across every regeneration. `source_hash` is SHA-256 of
  the project/source/session/notes view so a stale context is detectable; the
  generation itself never calls a model or network.
- `authoring_bundle`: `{format, schema_version, manifest, blobs}`. `blobs` is a
  map of SHA-256 content digest to `{compression:"zlib+base64", data, bytes}`;
  duplicate source bytes share one blob. `manifest` holds sorted sources
  (`motion_scene`, `script`, `scene3d`, `model`, `dependency`, `shader`,
  `animation`) with portable `sources/...` paths, relationships to media/clips,
  missing dependencies (with reasons) and unbundled external media
  (`bundled:false`), plus a `content_hash`. It packages MotionScene/script/code
  sources and their image/code dependencies, Scene3D documents and referenced
  models, shaders, animation/keyframe/curve definitions, and relationships to
  generated media and timeline clips. Render media is not duplicated. Every blob
  is bounded, compressed and digest-checked; a corrupt or missing blob is an
  integrity failure in `verify`. Lists are bounded; `MAX_PROJECT_FILE_BYTES`
  still bounds the complete `.orproj`.
- `assistant_sessions`: `{format, schema_version, compression, digest, bytes,
  data}` containing the neutral `ProjectAssistantSession` list compressed with
  zlib+base64. Sessions carry user/assistant/tool/decision/change/note/error/
  work-item entries, open items and related media/source/clip ids; hidden
  reasoning roles are skipped, obvious credentials are redacted, and no harness
  credentials or environment are stored. The archive digest is checked on
  decode.

### Schema 22: compact header and binary blob store (2026-12-29)

A schema-22 `.orproj` is a single compact JSON line (no indent) followed by a
binary store after the first `\n`: `<json>\n<store>`. The JSON `authoring_bundle`
blobs map holds references `{compression: "zlib"|"raw", bytes, offset, length}`
instead of inline base64 text. A blob is stored `zlib` when the zlib stream is
smaller than the source and `raw` otherwise, so already-compressed sources (MP3,
JPG, GLB, MP4) are stored once at their own size instead of 1.29–1.33× from
`zlib+base64`. `agent_context` is derived and not written (the decoder regenerates
it after resolving project-relative media; `agent_context_notes` carries authored
manual notes). A bundle `scene3d` source duplicating the inline `media[].source.scene`
and the derived `sources/animation/timeline.json` source are dropped on write and
re-derived in memory on read; project-owned media larger than 2 MiB is not
embedded (it stays in the project's `media/` folder, portability follows the
project folder). Recovery sidecars stay on schema 2 (the compact JSON envelope
written since 2026-12-28; v1 still reads). Measured on the survey files (copied
to /tmp): Minh hoạ về
AI 13.3 → 0.4 MB, Features clone 5.1 → 2.7 MB, One final showcase 4.6 → 2.9 MB,
racing60 6.4 → 5.5 MB, last-lantern 10.1 → 1.2 MB.

A version-23 (or any newer) file is refused as newer rather than parsed as 21. A version-20 or
older project opens with neither context nor bundle; the file session computes
context and bundle in memory on open (without bumping the revision) and writes
them on the next save. Opening or saving never rewrites timeline content, clips,
keyframes or media identity. The context and bundle are generated metadata: a
revision mismatch check compares user content ignoring these fields, so opening a
synced old file is not dirty. Bundle paths are relative/portable and never record
the creating machine's absolute paths; files are not executed when packaged,
read or extracted.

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
   and version (`CURRENT_RECOVERY_SCHEMA_VERSION`, now **2**) and is never written
   back as a project. Schema 2 holds the recovery document plus the base's
   identity (project id, base revision, user-content digest); schema 1 (full base
   document + recovery document) still reads. The `.orproj` schema is 22.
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

Three CLI verbs make the structure, and each does the two things a manifest entry
needs — the folder and the record — rather than only the record:

```text
or workspace group --root DIR --name NAME [--tags a,b]
or workspace add   --root DIR --file PROJECT [--group NAME]
or workspace fork  --root DIR --file PROJECT --to PATH [--name NAME] [--group NAME]
```

`group` derives the folder from the name (`Geometry Series` →
`groups/geometry-series`) but stores the two separately, so renaming a group does
not move its files. `add` reads the project file before recording it: an identity
copied from a stale manifest is how a workspace ends up naming the wrong project,
and `scan` would then report a disagreement it created itself. `fork` writes the
branch with `save_project_file_atomic` and records `forked_from`, and it refuses a
destination that already exists — the file there may be a branch somebody is
working in, and a fork is an additive operation.

**A fork is a new identity, not a copied file.** `ProjectDocument::forked_as`
takes a fresh `ProjectId` and the initial revision while keeping the name it is
given, the media library and the whole timeline. Two files sharing one identity
would be a workspace with two projects claiming to be the same project, which the
manifest refuses and which every revision check would then answer about the wrong
file; a lane proves the refusal by copying the parent file over the destination
and watching `scan` report both branches as an identity mismatch. The lineage
lives in the manifest rather than in the project file, because a project has to
stay openable on its own with no workspace around it.

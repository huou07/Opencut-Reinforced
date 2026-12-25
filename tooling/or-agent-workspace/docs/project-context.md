# Project context and authored sources

Scope: how a session reads the project's Agent Context, finds the source that
produced a generated asset, reads or edits that source through the bundle, and
searches the project's own Assistant history. Project mechanics are in
[project-safety.md](project-safety.md); the CLI surface is
[cli-first.md](cli-first.md).

## Read context first

Before changing anything in a project — and before asking for a timeline page,
scene file or session transcript — read its Agent Context:

```sh
tools/or project context --attach project.json --json
tools/or project outline --attach project.json --json
```

`project context` returns both structured data (`agent_context.data`) and the
same content as Markdown (`agent_context.markdown`); the human form prints the
Markdown. The context is generated from the project file, timeline, media and
asset metadata and the bundled sources. It is updated automatically when a
command changes the project and again when the project is opened or saved. It
does not call a model or the network.

Read `outline` when you need scene order, clip times, text/caption excerpts,
source relationships and open items without loading the whole context. When the
context says it is stale, run `tools/or project context-sync --attach project.json
--json` (or save the project) before relying on it.

## What the context contains

- Project/timeline facts: name, canvas, frame rate, duration, scene order,
  clip positions, visible text/caption excerpts, markers and AI video settings.
- Media and source map: which media item came from which source id, and which
  timeline clips use it.
- Things to preserve: keyframes, tone curves, effects, transitions, shaders,
  Scene3D scenes, models and bundled scripts.
- Open items: outdated generated assets, missing dependencies, unbundled
  external media, and each session's recorded open items.
- Authored notes, under `manual_notes`, are preserved across every regeneration.
  Add or replace them with `tools/or project context-note`:

```sh
tools/or project context-note --attach project.json --set "Purpose: …; Style: …" --json
tools/or project context-note --attach project.json --append "Decision: keep the intro title." --json
tools/or project context-note --attach project.json --clear --json
```

Never put secrets in manual notes or transcripts. The importer also redacts
obvious credentials, but the safe rule is not to write them there at all.

## Portable authoring bundle

The `.orproj` file embeds compressed, content-addressed source blobs and a
manifest. The manifest names every source, its kind
(`motion_scene`, `script`, `scene3d`, `model`, `dependency`, `shader`,
`animation`), digest, size, portable path and the media/clip relationships.
Identical content is stored once. Rendered video/audio media is not duplicated:
the manifest lists those as unbundled external media and `bundle verify` reports
whether they are available on this machine.

| Need | Verb |
|---|---|
| List sources, missing dependencies and unbundled media | `tools/or project source list --file PATH\|--attach POINTER --json` |
| Read one source (text; use `--output` for binary) | `tools/or project source read --file PATH\|--attach POINTER (--id ID\|--path PATH)` |
| Check what a generated asset came from | `tools/or project outline --file PATH\|--attach POINTER --json` |
| Edit a bundled source | `tools/or project source write --file PATH\|--attach POINTER (--id ID\|--path PATH) --from FILE --json` |
| Extract all sources to a folder (never executes them) | `tools/or project source extract --file PATH\|--attach POINTER --to DIR [--force] --json` |
| Re-scan local files and refresh context/bundle | `tools/or project source sync --file PATH\|--attach POINTER --json` (or `project context-sync`) |
| Check integrity, dependencies, external media, context sync | `tools/or project bundle verify --file PATH\|--attach POINTER --json` |

`source write` validates and stores the new bytes, updates the manifest digest
and context, and refreshes linked project data where the source is project-owned:
a `scene3d` write updates its 3D media item; a shader write updates the held
shader; a model or external motion/script source is mirrored to its origin file
when that file is available here. It never regenerates media automatically.
After a source edit, regenerate deliberately with the normal generation verb
(`motion publish`/`composition refresh`) or the app's render action, then verify
the clip still points at the regenerated media and save the project.

A bundled source's manifest path is portable (`sources/...`); do not hand-edit
the `.orproj` file. If a dependency could not be packaged, `source list` and
`bundle verify` name it and the reason instead of claiming the project is
portable. Missing, corrupt or mismatched blobs make `verify` fail its integrity
check; restore or edit the source via the CLI, then sync and save.

## Project Assistant sessions

Project sessions are transport-neutral, compressed records stored in the project
file. They never contain hidden model reasoning, token-streaming deltas, provider
credentials or machine environment. A session id is OR's project-scoped id, not a
harness's resumable session id.

| Need | Verb |
|---|---|
| List or search sessions | `tools/or project session list --file PATH\|--attach POINTER [--query TEXT] --json` |
| Read one session | `tools/or project session read --file PATH\|--attach POINTER --id ID --json` |
| Import neutral JSON/JSONL | `tools/or project session import --file PATH\|--attach POINTER --from FILE [--id ID] [--title TITLE] [--replace] --json` |
| Remove a session | `tools/or project session remove --file PATH\|--attach POINTER --id ID --json` |

The import format is one JSON object
`{"format":"or-project-assistant-session","schema_version":1,"id":"…",
"title":"…","entries":[{"role":"user|assistant|tool|decision|change|note|error|work_item",
"text":"…","tool_name":"…","state":"…","detail":"…"}],"open_items":["…"]}` or
JSONL entries with the same fields. Importing into an existing id merges entries,
open items and related ids instead of discarding history; `--replace` is the
deliberate full replacement. Thought/reasoning roles are skipped on import.

## Regeneration and portability checks

- Context never proves a video purpose that the project does not contain: if no
  authored notes or session history record it, the context states that fact and
  shows only derived timeline/media facts.
- A project copied as a single `.orproj` file keeps its bundled sources and
  sessions; `bundle verify` still reports unbundled media or missing external
  dependencies honestly.
- Run `tools/or project bundle verify --json` before handing a project to another
  machine or agent. `integrity_ok` covers checksums/blobs and session archive,
  `context_in_sync` covers the generated summary, `portable_complete` is false
  while dependencies or unbundled media remain, and `render_only_media` names
  generated assets that have no bundled source.

# Feature — Project Lifecycle

Last reviewed: 2026-12-22

Scope: create, open, save, reopen, recover, relink and recent-project behaviour
from the user's point of view, and the invariants that make it safe.

## User journey

New project → choose name/location → edit → explicit save → close → reopen with
the same state. A dirty project is protected on close, switch and exit. A crash
leaves a recovery checkpoint that the user can inspect, apply or discard.

## Contract

- A new project derives a safe `.orproj` filename suggestion from the entered
  title; the native save dialog lets the user choose another location or name.
- Save is explicit and atomic. Autosave writes only the recovery sidecar every
  30 s while dirty and never overwrites the canonical file. The sidecar holds one
  copy of the recovery document plus the base's identity (schema 2; schema 1
  sidecars still read); when the canonical file moved under a dirty session one
  salvage copy is written per distinct state and older copies are pruned.
- The summary's file status (disk revision, recovery candidate/conflict) is
  read from the canonical and sidecar files only when one of them changed since
  the last answer (stamped by size/modified/inode/change time), and a miss
  reads the canonical once. `project.summary` runs on every describe — the
  desktop viewer's 16 ms preview tick among them — and decoding a 13 MB
  `.orproj` twice plus the sidecar once per call held the host lock for tens of
  milliseconds every tick
  (`docs/evidence/2026-12-29/schema-22-compat-relink-and-desktop-edit-burst.md`).
- A destination another program holds is outlasted, not reported at once: the
  file layer retries for 267 ms, and an explicit save keeps trying above it for
  eight seconds — twice the longest stall measured on a loaded machine (3.688 s).
  The base is re-read between attempts, so a file that someone else wrote while
  the destination was locked stops the save as a conflict instead of being
  overwritten. A save that takes longer than 200 ms says "Saving…" in the
  application bar; one that lands at once says nothing, and a window closed
  before the notice appears cancels it rather than leaving the timer armed. Every refusal the app has wording for reads that wording whichever surface
  produced it: the save path used to special-case a handful of codes inline and
  pass everything else through as the engine's own text, so the "locked by
  another program" sentence was unreachable from the save button. And a code the
  mapper has wording for does not also carry wording written beside it: the close
  path needed one extra fact and now composes it around the mapper's sentence
  instead of keeping a second copy, because two copies is how
  `PROJECT_FILE_CHANGED` came to read two different ways.
- Publishing a finished file is the same wait for a stronger reason: the file is
  the product of the whole render, so an export does not give up because a viewer
  held the previous one open. It spends the same eight seconds, reports a held
  destination by name instead of the operating system's "Access is denied", and
  there is one publish path — no caller can choose the form that fails fast for
  the work that cannot be re-done cheaply. An image sequence publishes by
  renaming its folder, so there a held destination is temporary by definition.
- Every refusal has a sentence, and it is ONE sentence per code: the export
  surface reads the same rule the save surface does. Seventeen codes can come back
  from an export and only one of them had wording, so the other sixteen showed the
  engine's text — `add timed timeline content before exporting` addresses whoever
  composed the programme, not whoever pressed Export. They live in one table
  (`exportRefusalSentence`) that both the export panel and the job centre read, so a
  refusal cannot read two ways depending on which of them drew it. A code the table
  does not know still falls through to the engine's message, which is how a new one
  stays visible instead of being folded into a generic apology.
- Opening validates stored media URIs without opening or probing sources.
- A stale exact-base save is rejected as a conflict; the user resolves it.
- Schema migrations run on open; opening a v1 project works and an unknown future
  version is rejected.
- A missing or offline source is a relink problem: `media.relink` re-probes and
  replaces the source under the existing `MediaId`, preserving timeline
  references, and is undoable.
- Recent projects show the saved name; renaming a project updates the recent
  display name without changing its last-opened time.
- From the served Web page, the same lifecycle works on host paths: create, open,
  save, Save As, close and switch a project; the page's recent list is browser-local
  and the host's active project is restored on reload. Two surfaces that choose the
  same canonical project path edit the same live host handle, while different
  projects stay separate host sessions.

## Portable context and authored sources (schema 21)

A project file carries the working context needed to continue editing on another
machine, alongside the timeline and media library:

- **Agent Context** — auto-generated structured outline plus a readable Markdown
  summary inside `.orproj`: project/timeline facts, scene order and clips, visible
  text/caption excerpts, source→asset→clip map, keyframes/curves/effects/shaders,
  session summaries, open items and unbundled media. Authored `manual_notes` are
  preserved. It updates automatically after commands and on open/save; it never
  calls a model or network and never invents a purpose absent from the project.
- **Authoring bundle** — compressed, content-addressed (SHA-256 deduplicated)
  source blobs plus a manifest: MotionScene/code-to-video scripts and their
  dependencies, Scene3D documents and model files, shaders, keyframe/curve/
  animation definitions. It records precise source→generated-media→clip links
  and stable source ids, uses portable `sources/...` paths, and refuses to
  silently pretend a project is complete: external media and missing dependencies
  are listed with reasons and reported by `bundle verify`. Render media is not
  duplicated. Scripts are never executed on open, packaging or extraction.
- **Project Assistant sessions** — a compressed, neutral archive of project-scoped
  conversation entries (prompts, assistant answers, tool calls, decisions,
  changes, open work), with hidden reasoning skipped and obvious credentials
  redacted. Importing into an existing id merges history by default; `--replace`
  is deliberate. Provider session ids and machine environment are never assumed
  or stored.

CLI: `or project context`, `context-note`, `context-sync`, `outline`, `source
list|read|write|extract|sync`, `session list|read|import|remove` and `bundle
verify`, each with structured `--json`. Source write validates and updates the
bundled bytes, mirrors an available origin file, and updates project-owned data
(Scene3D media, held shader) while never auto-regenerating media; regeneration
stays deliberate.

Measured on real projects, release CLI, Debian (2026-12-22): the 98-clip
`Cinematic Showcase Assistant Run 2` project (544,273 B, 6 Scene3D media,
`/tmp/real-portable`-style copy) opened + synced + saved in 80 ms cold / 38 ms
warm, context read 21 ms, bundle verify 17 ms, and final file 2,320,653 B (4.26×,
mostly the 1.50 MB model dependency and 189 KB animation source, compressed and
deduplicated); user content compared equal in JSON was unchanged. The
`One final showcase` project (59 media, 9 3D scenes, 14.3 MB of GLB models) grew
from 428,635 B to 5,113,850 B and synced in 397 ms first-run (model blobs reused
on warm saves), with no media/video content changed. A real MotionScene source
(`fx-sweep.ormotion.json`) was edited through `project source write` and
regenerated through `composition refresh`; its output media file changed while
its timeline clips kept the same media id/source link. Importing a real
80-entry Assistant transcript into a project session compressed its archive to
about 10 KB. The installed Agent workspace routes every new session to
`docs/project-context.md`, which requires reading Agent Context before editing
and then querying sources/session history as needed.

## Implemented

Create/open/save/recovery/recovery-inspection and conflict handling; recent
projects on desktop and Android SAF rebind; relink for desktop local files and
Android SAF items; folder import. Schema 18 saves live 3D scene media (its model
dependencies are copied beside the project; a missing model is reported at
render time, not as a corrupt project) and schema 19 saves optional per-clip
background removal; a newer schema is refused with the standard newer-version
message rather than opened as damaged. Verified by reopening the showcase project
in both surfaces and re-rendering a clip after an edit. The served Web page uses the same host lifecycle
and local project workspace; its recent list is stored in the browser.

## Deferred

Pinned/archived project organisation, snapshots and version history, project
consolidation, bulk offline-media relink, workspace presets, and clean-machine
install/upgrade/uninstall verification.

## Where

- `crates/or_core/src/` — document, storage, recovery, session
- `apps/or_app/lib/` — home, project dialogs, dirty-state guards

## Acceptance

A real app run must show the interaction and the resulting canonical state
(project file bytes and revision), not only a widget test or CLI call. See
[operations/verification.md](../operations/verification.md).

## Related

- [architecture/project-format.md](../architecture/project-format.md)
- [specs/features/project-lifecycle/spec.md](../specs/features/project-lifecycle/spec.md) — the normative contract this document describes
- [architecture/control-plane.md](../architecture/control-plane.md)

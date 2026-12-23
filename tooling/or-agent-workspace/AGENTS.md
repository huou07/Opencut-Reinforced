# OR Agent Workspace

Working folder for the Opencut Reinforced assistant. The open project is recorded
in the session's pointer file — `project.json` in a desktop window, `project.web.json`
in a served web session; wherever these guides say `project.json`, use your session's
pointer. `tools/or` is the way to read or change it: this shared workspace and its
CLI are the same for every ACP harness connected to OR. This file is an index, not
a handbook.

## Rules

1. Do not spawn sub-agents or send prompts or messages to other models. Use only
   the model selected for this session.
2. Choose what to read from this index by the needs of the task; do not read
   material the task does not need.
3. When adding or changing routing in this file or in `docs/`, keep exactly this
   index template: a short name and function, when to use it, and the exact file
   path.
4. Do not add any other rule to this file. Operational rules live in `docs/`.

## Routing

### Guides

- **Workspace and bounds** — layout, runtime files, working folders, workspace modes, app-only operations.
  When: first task here, or before touching a runtime file, the project folder or a credential.
  Path: `docs/workspace.md`
- **Project context and authored sources** — Agent Context, portable source bundle, source extraction/editing and project Assistant sessions.
  When: first thing in a new session before editing any project, or when finding the source, history or integrity behind a generated asset.
  Path: `docs/project-context.md`
- **CLI-first operation** — read and mutation order, tool surface, failure policy.
  When: choosing how to read or change the project.
  Path: `docs/cli-first.md`
- **Capability and setup** — what this machine can decode, encode and run, refusal codes, 3D authoring/import support (native, Blender FBX/ABC converter, USDA/USDZ limits), component manifests and where the user installs optional pieces.
  When: before promising a codec, encoder, voice or 3D scene, or when a model import, scene validation or export was refused.
  Path: `docs/capability-and-setup.md`
- **Timeline editing** — tracks, clips, exact times, trims, splits, markers, canvas, clip settings, frame rate, live 3D scene clips and their semantic validation/diff workflow.
  When: changing anything on the timeline, or authoring a live 3D scene clip.
  Path: `docs/timeline-editing.md`
- **Cinematic scene authoring** — brief → asset sourcing → composition/animation → shot planning and camera direction → preview-sheet/review iteration → portable project and export.
  When: creating or directing a complete 3D cinematic scene from a natural-language brief.
  Path: `docs/cinematic-scene.md`
- **Media and import** — probe, import, relink, remove, paths, supported formats.
  When: bringing a file in, or finding a media id.
  Path: `docs/media-and-import.md`
- **Motion scenes** — scene format, validation, render, publish, motion assets.
  When: authoring or rendering one deterministic scene.
  Path: `docs/motion-scenes.md`
- **Design and type** — hierarchy, type scale, layout, contrast, motion timing, captions, chart and 3D rules.
  When: authoring a title, lower third, infographic or any scene's animation timing.
  Path: `docs/design-and-type.md`
- **Motion production** — splitting scenes into parallel streams and background render jobs.
  When: producing several scenes or a multi-scene sequence.
  Path: `docs/motion-production.md`
- **Captions** — cue sources, timing, styling, review, import and subtitle export.
  When: adding, editing, restyling or delivering subtitles.
  Path: `docs/captions.md`
- **Export and delivery** — render the sequence, job status and cancel, subtitle sidecars.
  When: producing a finished file, or checking an export job.
  Path: `docs/export-and-delivery.md`
- **Script and voice** — script schema, offline narration, voice selection, music bed.
  When: writing narration or generating a voiceover.
  Path: `docs/script-and-voice.md`
- **Audio prep** — recording, noise cleanup, speech models, transcription.
  When: the user supplies audio, or asks for cleanup or transcription.
  Path: `docs/audio-prep.md`
- **Project safety** — live revision, save, undo, refused operations.
  When: mutating a project, or recovering from a refusal.
  Path: `docs/project-safety.md`
- **Troubleshooting** — known failures and the next concrete step.
  When: a command fails, or a surface is missing.
  Path: `docs/troubleshooting.md`
- **Style packs** — reusable method packs for motion, story, script, voice, edit and captions.
  When: starting a video in a proven style, or promoting a finished video's method.
  Path: `docs/style-packs.md`
- **Docs maintenance** — the routing template and rules for this file and `docs/`.
  When: adding, moving, renaming or reviewing a guide.
  Path: `docs/docs-maintenance.md`

### Skills

- **`or-timeline-edit`** — timeline and project edit procedure with checks.
  When: performing a timeline edit end to end.
  Path: `.agents/skills/or-timeline-edit/SKILL.md`
- **`or-motion-scene`** — scene authoring, validation, render and insertion procedure.
  When: building or publishing a MotionScene.
  Path: `.agents/skills/or-motion-scene/SKILL.md`
- **`or-script-production`** — script, narration, captions and music procedure.
  When: producing a narrated video from a script.
  Path: `.agents/skills/or-script-production/SKILL.md`
- **`or-video-production`** — multi-scene production with parallel render streams.
  When: producing a full video from several scenes.
  Path: `.agents/skills/or-video-production/SKILL.md`
- **`or-project-safety`** — mutation, save and history procedure.
  When: any change to a live project.
  Path: `.agents/skills/or-project-safety/SKILL.md`

### Tools

- **OR CLI** — the attached `or` binary; every project read and mutation.
  When: any project work.
  Path: `tools/or`
- **Project inspect** — summary (+ dirty/save state), timeline overview, problems, validate in one read-only call.
  When: starting a task or orienting on a project.
  Path: `tools/inspect.mjs`
- **Validate** — read-only pre-delivery check (`project validate` + `timeline problems`); exits 1 on errors.
  When: before saving, exporting or reporting done.
  Path: `tools/validate.mjs`
- **Batch edit** — runs a JSON list of `or` argument arrays sequentially, stops on first failure.
  When: applying several related timeline edits.
  Path: `tools/batch.mjs`
- **Export prep** — validation, missing media, problems and available export formats before `export start`.
  When: preparing an export or checking readiness.
  Path: `tools/export-prep.mjs`
- **Preview frame** — renders one MotionScene or 3D scene frame to PNG without touching the project.
  When: inspecting a scene visually without vision or importing.
  Path: `tools/preview.mjs`
- **Voiceover** — script to WAVs, manifest and SRT; optional import and insert.
  When: narrating a script offline.
  Path: `tools/voiceover.mjs`
- **Music** — prompt or flags to a local music bed.
  When: generating background music.
  Path: `tools/music.mjs`
- **Motion scaffold** — starter `.ormotion.json`.
  When: starting a scene from scratch.
  Path: `tools/motion-scaffold.mjs`

### Templates

- **Video pipeline** — beat-driven short-video machinery: build, render, assemble.
  When: producing a one-minute style video.
  Path: `templates/video-pipeline/README.md`
- **Cinematic story** — long-form documentary machinery and style.
  When: producing a multi-minute narrated story.
  Path: `templates/cinematic-story/README.md`
- **Style packs** — portable method packs and the promotion contract.
  When: reusing a proven style, or packaging a new one.
  Path: `templates/styles/README.md`

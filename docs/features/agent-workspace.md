# Feature — Agent Workspace

Last reviewed: 2026-12-22

Scope: the workspace the assistant opens by default, its `AGENTS.md` index,
guides, skills and tools, and how the app installs and binds it to the open
project. The assistant transport itself is [assistant.md](assistant.md).

## Contract

The assistant session starts in an app-installed **agent workspace**, not in the
project folder. The workspace is a normal directory the harness can read and
write, organised like this repository's own routing. The served Web page's
Assistant uses the same installed workspace: the host writes its own session
pointer, `project.web.json` (the desktop window keeps `project.json`), plus the
session pointer and `app_support_path` before each prompt, so its agent tools attach
to the same project the page has open without clobbering the desktop pointer.

| Path | Holds |
|---|---|
| `AGENTS.md` | the index: one routing entry per guide, skill and tool, with the task trigger and the exact path |
| `docs/` | one guide per operating concern: workspace layout, CLI-first operation, timeline, media/import, motion scenes, motion production, captions, export and delivery, project safety, script/narration/music, audio prep (recording, clean-up, speech models), capability and setup (what this machine decodes, import refusal codes, where optional pieces are installed), design and type (hierarchy, type scale, motion timing), troubleshooting, style packs and docs maintenance |
| `.agents/skills/` | task skills discovered by the harness skill provider (`or-timeline-edit`, `or-motion-scene`, `or-project-safety`, `or-script-production`, `or-video-production`) |
| `tools/` | `or`, the app's CLI bound to this build, `motion-scaffold.mjs`, `voiceover.mjs` and `music.mjs`; the CLI carries the file-level verbs the tools do not (clean-up, transcription, motion publish and the asset library) |
| `scenes/` | scene sources the agent authors |
| `templates/video-pipeline/` | the default workflow for a complete narrated motion-scene video: scaffold, narration, beat scenes, parallel render and one assembly pass |
| `templates/cinematic-story/` | the long-form chaptered documentary workflow and its style |
| `templates/styles/` | method-only style packs (showcase now, documentary by reference) and the promotion contract |
| `work/` | scratch files and imported copies |
| `project.json` | desktop-window marker: project name, project file, session descriptor, `app_support_path`, `motion_library_path` |
| `project.web.json` | served-web-session marker with the same fields for its live project |
| `or-cli.json` | app-written marker: the `or` executable used by `tools/or` |

The agent reads `AGENTS.md` automatically as its session instruction file. The
index says which single guide answers a task, so the agent does not preload the
whole workspace. For a whole video, explainer or multi-scene motion piece the
first route is `templates/video-pipeline/README.md`; the template already
materialises scenes in parallel (three workers by default) and assembles them in
one pass, so the assistant does not render beats one at a time unless the user
asks for that. A style pack holds the reusable method (timing, palette, camera,
beat shape, cue rules, voice settings) without any story content; the machinery
templates hold the scripts. `.agents/skills` is the harness's project skill root;
the app does not copy skills into a user-global directory.

The installed skills are readable from the CLI as well as invocable by a model:
`or workspace skills --root DIR` lists each folder's name and the one-line purpose
from its front matter (`--json` carries name/description/path and the folder it
read), and `or workspace skill --root DIR --name NAME` prints one whole skill file
so a harness or a person can load it in one step instead of walking the tree. A
name that is not installed answers `SKILL_NOT_FOUND` with the list command in the
message, and a path-shaped name finds nothing rather than reading outside the
folder.

## A reading verb refuses an option instead of dropping it

`or effects presets list --query TEXT` used to answer with the whole store. The verb
read the preset directory and never consulted the option parser, so a caller that
asked to filter a listing received every row and no hint that the filter was
discarded — which reads as "there is only one preset" rather than as an error. The
same was true of `or effects transitions list`.

Both now pass their arguments through the same parser the writing verbs use, with no
flags declared, so an option neither takes is refused with `unknown option`. A lane
probes one unknown flag per sub-action of all four nested groups (`motion asset`,
`assets user`, `effects presets`, `effects transitions`) through the shipped binary,
because the flag-vs-usage surveys cannot see this case: they compare what a usage
LINE promises against what a verb ACCEPTS, and a verb that parses nothing accepts
everything.

## Every verb the help names is a verb the refusal names

An agent learns the CLI surface without documentation, from two places: the
`--help` block for a noun, and the sentence an unknown action prints. Those two
now name the same set.

They did not. `or timeline --help` documented 48 verbs and all 48 dispatched, while
the refusal listed 44: `add-keyframe`, `clear-animation`, `loudness-target` and
`plan` were missing. Guessing a verb is exactly how an agent finds the surface, so
`or timeline plans` taught it a surface that did not include `plan` — the verb the
render-plan guides tell it to use.

Fixing that one list was worth nothing on its own, so the same comparison ran
against every noun with an action list and found two more gaps: `or project`
documents `audit` and `receipt` and its refusal named neither — `receipt` is the
verb that answers what a delivered file actually rendered — and `or effects`
documents `transitions` and its refusal named only the other three.

`crates/or_cli/tests/commands.rs` now has two lanes for this, one for the timeline
list and one over `project`, `media`, `motion`, `workspace`, `export`, `assets`,
`effects` and `composition`. Both parse the help OUTPUT, assert each documented verb
answers its own scoped help, and assert the refusal names every one — because a
lane that compared a constant with itself would agree with itself. `lut` and
`recovery` print no help block, and a nested noun like `or effects presets` has no
scoped help, so those are outside the check and are named as such in the evidence
page rather than silently skipped.

The same question applies one level down, to the flags on a verb's own line, and
two more defects were there. `or timeline tracks` is printed on a line it shares
with `markers`: `tracks|markers … [--offset N] [--limit N]`. `markers` really does
paginate, while `timeline.tracks` calls `parse_empty_arguments` — so the line
promised pagination that half of it refused. `roll-clip` printed the `--edge
start|end --to NUM/DEN` shape of its neighbour `trim-clip` while the command it
sends rolls a shared boundary by a signed `--delta`.

The reverse direction mattered more. `set-clip-visual` accepts `--bypass`,
`--clear-effects` and `--preset` and printed none of them; `--preset` is how a
saved look is applied, which the effects guides tell a person to use. A flag
nobody documents still works, so the only way to find it is to guess the right
word — which is the same failure as the verb list, with less to read.

Both directions are lanes now, over all 48 timeline verbs. The second one runs its
few thousand probes in parallel (53 s serial, 4 s at eight workers) and reports
`or timeline set-clip-visual accepts --preset and never prints it` when a flag goes
missing from a line again.

## Installation

- The source tree is `tooling/or-agent-workspace/`. `node build.mjs` packs it into
  the checked-in Flutter asset `apps/or_app/assets/agent_workspace/bundle.json`;
  `node --test` fails when the two drift apart.
- On assistant initialisation the app installs the bundle into
  `<application support>/agent-workspace/`. Bundle paths are validated at parse
  time: absolute paths, `..` segments and platform separators are refused, so an
  asset can never write outside that folder.
- A bundle carries a version and a content fingerprint (SHA-256 of its files,
  computed by `build.mjs`). While both are unchanged, a missing framework file is
  restored and an existing one is left alone, so an agent (or the user) may edit
  the instalment. When either changes, every framework file is refreshed from the
  bundle; `work/` and any file the bundle does not list survive. Framework files
  are app-owned; notes and outputs belong in `work/`.
- `tools/or` is regenerated on every connection, so moving the checkout or
  rebuilding the CLI does not leave a stale path. It is quoted for paths with
  spaces and made executable where the platform supports it.
- A packaged local bundle carries the `or` CLI in `Contents/MacOS/or`, beside the
  app executable. The assistant probes a saved or configured CLI (`or version
  --json`) and prefers that sibling copy when the saved path cannot start; an
  unpackaged run still falls back to a checkout `target/{debug,release}/or`, so
  the assistant keeps working after the `.app` is moved out of the repository.

The installed index routes a new session to `docs/project-context.md` before
editing: read `or project context --attach project.json --json` (and
`project outline`), then query `project source ...` / `project session ...` as
needed. `docs/project-context.md` is the one guide for Agent Context, the
portable source bundle, and project Assistant history; the guide explains the
manual-note preservation rule, source write/regeneration flow, extraction (never
executed), and `bundle verify`. The source tree is
`tooling/or-agent-workspace/docs/project-context.md`; the pinned bundle version
is 23.

## Workspace choice

Assistant settings offer three modes:

- **Agent workspace** (default) — the installed folder above. Its whole point is
  the routing index.
- **Project folder** — the open project's directory, for a user who wants the
  agent's file tools to see media beside the project.
- **Choose a folder** — a path the user picks; it is restarted into a new
  conversation.

The choice is a local preference. Settings written before modes existed keep
their chosen folder and otherwise adopt the agent workspace. The workspace does
not follow the open project: opening another project updates `project.json` and
the MCP pointer, not the session folder.

## Project binding

The workspace never holds canonical project state. `project.json` (desktop) or
`project.web.json` (served web session) is the marker the agent names the project
by and attaches the CLI through: it carries `descriptor_path`, and `--attach` on the
session's pointer follows it to the running app on every call. Reads and edits
go through the `or` CLI, the single surface for every ACP harness; there is no
MCP server. Every guide repeats the rule that a `.orproj` file or the project
directory is never edited directly. Importing an absolute path is the one file read outside the
workspace, and it is a project command.

`project.json` also carries `app_support_path` (the application-support folder that
holds `narration-settings.json` and the cleanup output) and `motion_library_path`
(the app-level motion library beside the workspace). The CLI resolves the library
from the pointer it attaches through, so `or motion asset ... --attach
project.json` and `or motion publish --attach project.json` use the same folder the
app shows, and `--library` only overrides it for one call. The assistant session
pointer carries the same path, so every session agrees.

Every project edit has a validated CLI verb. The timeline settings verbs cover
what the inspector shows — `set-clip-visual` (transform, crop, opacity, effects,
transitions), `set-clip-audio` (gain, pan, fades), `set-clip-playback` (speed,
reverse, freeze), `set-canvas`, `set-shutter`, and `move-clips` for a group — and
`timeline set-text` covers title and caption styling. `export start|status|cancel`
renders the sequence, and `captions export` writes subtitles. Microphone
recording, cloud narration and the speech-model picker remain app-only because
they are capture or provider surfaces, not project edits.

## Bounds

- The bundle is compiled into the app; installing it writes only inside
  `<application support>/agent-workspace/`.
- No secret is written into the workspace. `project.json` and `or-cli.json`
  contain paths, not credentials; the CLI resolves the descriptor and the
  harness resolves its own credentials.
- The workspace adds no tool surface: the `or` CLI, the agent's `or` MCP server
  and the harness skill catalog are the ones the assistant already had.
- Android has no assistant, so it has no installed workspace.

## Verification

- `cd tooling/or-agent-workspace && node --test test/bundle.test.mjs test/tools.test.mjs`
  — the checked-in bundle matches the source, every guide and skill is routed,
  skill frontmatter matches its directory, the scaffold emits a scene the real
  validator accepts (camera included), `music.mjs` writes a valid PCM WAV,
  `voiceover.mjs --plan` is side-effect free, and a macOS `say` run derives exact
  caption timings.
- `cd apps/or_app && flutter test test/agent_workspace_test.dart
  test/assistant_workspace_test.dart test/assistant_settings_test.dart` — path
  safety, versioned installation, runtime files (including `motion_library_path`),
  default resolution, CLI resolution from a packaged bundle and settings
  migration.
- `scripts/package_local_macos_app.sh` copies the `or` CLI into
  `Contents/MacOS/or` and refuses a CLI with a non-system runtime dependency;
  `scripts/check-repo.sh` and `codesign --verify --deep --strict` cover the
  package.
- With a project open, `tools/or project summary --attach project.json --json`
  run from the installed workspace resolves the pointer and reads the live
  revision (`crates/or_cli/tests/semantic_cli.rs` covers the pointer form).
- The real-app journey: open the assistant in a packaged build, confirm the
  session workspace is the installed folder, and confirm the harness reports the
  workspace `AGENTS.md` and the five skills. The bundle test also refuses any
  `videos/` entry, so a finished production cannot ship as workspace content.

## A refusal names the move, not the engine's fragment

The window has one table that turns a refusal code into a sentence. Twenty codes a
timeline or media command can return were not in it: a locked track, a clip that is no
longer there, a group still fed by tracks, media already imported, a drop that lands
inside a clip. Each reached a person as lowercase engine prose — "timeline clip overlaps
another clip on the same track" — which describes the state and says nothing about what
to do with the clip in hand.

All twenty now say what resolves them: unlock it in the track header, trim the clip it
runs into, point those tracks elsewhere. The set is enumerated from
`operation_error_code`, the function that decides every code path that reaches the
window, and the lane asserts both halves — the sentence is present, and the engine's
text did not win.

The set is now derived rather than restated. `OperationErrorCode` publishes with
`SCREAMING_SNAKE_CASE`, so a variant's NAME is the code it writes, and
`crates/or_app_bridge/tests/refusal_sentences.rs` reads the variant list out of
`crates/or_core/src/application/types.rs`, derives each code the way serde does, and
requires one in the app's table. A lane that listed the twenty by hand would pass for
ever while the twenty-first reached a person as engine prose — which is how the first
twenty got there.

Both directions are held: a sentence removed from the table reports which code a person
would now read the engine's words for, and a refusal ADDED to the enum reports the code
that did not exist when the lane was written.

The project HOST's own refusals are held the same way. Six codes a project command can
be refused with had no sentence — a host that is closing, that lost its lock, that was
replaced under an attachment, a stale revision, a different project id, a stale instance
— and each reached a person as the engine's fragment: "project host is closing" beside a
save button that had already been pressed. They now say whether the work survived and
what to do next, and `crates/or_app_bridge/tests/project_refusal_sentences.rs` scans the
project API for project-level literals so the next one cannot arrive without a sentence.
It scans the API rather than modelling the functions that write the codes, because the
export table's first extractor modelled its shapes and found four of eighteen.

## Gaps

- No in-app editor or "reveal in Finder" for the workspace; it is a folder the
  user opens from the filesystem.
- Framework files are replaced on a bundle version bump; user edits to a guide
  do not merge.
- No per-project workspace or per-project library; the workspace is shared by
  every project this app opens.
- The production tools are model-free except for transcription; narration uses
  the system `say` voice and music is synthesised, so quality is bounded by
  those local providers. A cloud voice or a recorded take exists only in the app.
- Recording, cloud narration and the speech-model picker are app-only; the
  CLI cannot capture from a device or choose a provider. Every edit, export and
  subtitle file is CLI-capable.
- Transcription is a host service: `or captions transcribe` needs the running app
  and the model the app installed.
- A project-folder or chosen-folder workspace has no `project.json` pointer, so
  the CLI attach guidance only applies to the default agent workspace; those
  sessions cannot attach the CLI until the user switches to the Agent workspace.

## Where

- `tooling/or-agent-workspace/` — source tree, bundle build, production tools and tests
- `tooling/or-agent-workspace/templates/styles/` — method-only style packs and the promotion contract
- `tooling/or-agent-workspace/tools/voiceover.mjs` — script narration, timing and captions
- `tooling/or-agent-workspace/tools/music.mjs` — procedural background bed, prompt or flags
- `apps/or_app/assets/agent_workspace/bundle.json` — packed bundle
- `apps/or_app/lib/assistant/agent_workspace.dart` — parse, install, runtime files
- `apps/or_app/lib/assistant/assistant_controller.dart` — default and mode resolution
- `apps/or_app/lib/assistant/assistant_settings.dart` — workspace mode preference

## Related

- [assistant.md](assistant.md)
- [motionscene.md](motionscene.md)
- [skills.md](../operations/skills.md)
- [security-boundaries.md](../architecture/security-boundaries.md)
- [../specs/features/agent-workspace/spec.md](../specs/features/agent-workspace/spec.md) — the normative contract this document describes

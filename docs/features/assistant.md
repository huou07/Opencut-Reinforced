# Feature — Assistant Panel

Last reviewed: 2026-12-24

Scope: the in-editor AI panel, its connection to a local DeepSeek Harness over
ACP, the `or` CLI surface and MCP fallback that edit the open project, and the
states the panel must show. The desktop window and the served Web page share the
same Assistant; on the page the host owns the process and the page only carries the
connection. Architecture rationale is
[ADR 0009](../adr/0009-assistant-panel-and-harness-boundary.md).

## Surface

- The right rail has two tabs: **Inspector** and **Assistant**. The assistant
  reuses the inspector slot; it is not a new shell region.
- Keyboard: `Cmd/Ctrl+Shift+A` opens the Assistant tab. The command palette has
  **Show Assistant Panel** and **Show Inspector Panel**.
- The panel header shows connection state and actions: new conversation,
  reconnect, settings. Switches never fork project state.

## Connection

- OR starts the installed harness as `dsh --profile acp --patch <overlay>` and
  speaks ACP v1 over newline-delimited JSON-RPC stdio. On the served page the host
  starts that process and proxies connect, prompt, configuration, permission and
  event traffic over `/api/assistant/*`; the page's `RemoteAssistantClient` never
  starts a local executable or reads harness credentials. On macOS this requires the
  unsandboxed Developer Preview build: a sandboxed child would inherit the app's
  sandbox and could not read the harness credentials or run its own bridge.
- On the served page, a connect request while the host already owns a session adopts
  that live session (returning its id, model options and event cursor) instead of
  failing. A reloaded page returns to the same conversation, and Reconnect is
  disabled while a session is connected. Verified 2026-12-16 in the
  [browser receipt](../evidence/2026-12-16/the-browser-owns-the-project.md).
- On the Web surface the host performs detection and launch: `GET
  /api/assistant/status` lists every installed harness with its path, the page
  sends the chosen harness kind on connect, and the host searches the same
  install roots as the desktop plus versioned nvm/pnpm paths a GUI-launched app
  cannot see. A `Command Code (ACP)` entry runs `cmd acp` directly. The host
  passes `LD_LIBRARY_PATH` (and FFmpeg prefix variables) to the `or mcp` entry so
  the CLI's shared libraries resolve, and translates a copied web-profile
  `acp-command-code` provider to the `commandcode` provider the `acp` profile
  registers.
- The overlay is generated per connection: the active dsh profile's provider
  catalog and default provider/model are copied, the `acp` bundle selects that
  model, and the persona is replaced with OR's editing contract. The overlay
  contains no secret; the harness resolves credentials itself.
- **Workspace** selects the session working directory and the address the agent's
  file tools see. The default is the app-installed **agent workspace**
  ([agent-workspace.md](agent-workspace.md)): its `AGENTS.md` routes the agent to
  the one guide a task needs. Assistant settings also offer the open project's
  folder or a chosen folder. Changing the choice starts a new conversation; the
  workspace does not follow the project when another project opens.
- **Model** and **reasoning effort** come from the session's advertised ACP
  configuration options, including the newer `models` object exposed by Claude
  Code (selected through `session/set_model`) and Pi's `thought_level` option.
  The choice is persisted and applied to the next connection and the live
  session. Empty or malformed discovery degrades to no choices instead of
  leaving a stale model from an earlier harness.
- **Harness** selects which ACP harness the panel starts: Auto-detect,
  DeepSeek Harness, Command Code, Claude Code, Codex, OpenCode, Antigravity, Pi
  or a custom command. Harness names carry no redundant `(ACP)` suffix; ACP is
  the shared transport. Detection is one platform seam, so Windows, Linux and
  macOS follow the same rules: the app looks for the executable of the
  *selected* kind — `dsh`, `cmd`, `claude-code-acp`, `codex-acp`, `opencode`,
  `agy` or `pi-acp` — on `PATH` (split on `;` on Windows), in the per-platform
  install folders, in `~/.local/bin` and in the package-manager roots a GUI
  launch does not inherit (`~/.bun/bin`, `~/.cargo/bin`, `~/.npm-global/bin`,
  `~/.local/bin`, `~/.pi/agent/bin`, `~/Library/pnpm`, `%APPDATA%\npm`, and
  the DeepSeek Harness program folders on Windows, the Antigravity CLI's default
  `%LOCALAPPDATA%\agy\bin` and a per-user Node install `%LOCALAPPDATA%\node`).
  Antigravity launches `agy acp`; Pi launches the ACP adapter `pi-acp` (which starts
  `pi --mode rpc`). On Windows a bare name resolves its runnable `.exe`/`.cmd`/`.bat`
  shim before an extensionless POSIX script of the same name (npm global folders
  hold both `npm` and `npm.cmd`; CreateProcess cannot run the bare script).
  Auto-detect tries DSH, Command Code, Claude Code, Codex, OpenCode, Antigravity
  and Pi, and adopts the kind it finds.
- A stored path is honoured only when it plausibly belongs to the selected
  harness (judged by the executable name) or when the kind is Custom; otherwise
  it is ignored in favour of discovery, so a path detected for DSH cannot stand
  in for a Codex or OpenCode selection. Windows names are probed with `.exe`,
  `.cmd`, `.bat` and `.com`, and the DSH overlay is read from `$DSH_HOME/profiles`,
  `~/.dsh/profiles` or `%APPDATA%\dsh\profiles`, whichever exists.
- Detection reports what it found, or that the selected harness is missing with
  its install hint; the panel wait state names the harness that is starting.
  A CLI without its ACP adapter (`missing_adapter`) is reported with the adapter
  package and OR installs it in place into `<app_data_root>/assistant/adapters/`
  ("Install ACP & Connect", `POST /api/assistant/install-adapter`,
  `or assistant install-adapter`); the npm child runs with the node/npm folders
  on `PATH` so a launcher-window `PATH` still resolves `env node`.
- OR's permission policy is `danger-full-access` for every harness: when a
  session advertises a `mode` option with a full-access preset (codex-acp's
  `agent-full-access`), connect selects it so the harness's own sandbox does not
  start the session under a different preset than the UI states.
- If the harness or the `or` CLI cannot be found, the panel shows a setup error
  with the concrete fix; it never sends a prompt into a session without tools.
  A saved CLI path is probed with `or version --json`: a binary that cannot
  start (missing shared libraries, moved build) is reported with its stderr and
  falls back to the CLI bundled beside the app. **Settings → External tools**
  repeats detection, opens the harness download page and lets the user point at
  an executable instead of editing settings by hand.

## Editing

The agent's default editing surface is the `or` CLI bound to this build
(`tools/or` in the workspace). Every command attaches to the running app through
the session's workspace pointer (`project.json` on desktop, `project.web.json` on
a served web session); the CLI follows its `descriptor_path` on each call, so the
app, the CLI and the assistant share one session, one project and one history. The persona and the workspace guides route reads and mutations
through the CLI and treat the MCP tools as a fallback. A packaged bundle ships the
CLI beside the app binary (`Contents/MacOS/or`, or `or.exe` next to
`or_app.exe`), so the assistant does not depend on the checkout's `target/` after
the app is installed. The workspace wrapper matches the host: a POSIX `tools/or`
shell script or a `tools/or.cmd` batch file, both invoking the same CLI.

The harness still receives one MCP server named `or`; its tools appear to the
model as `mcp__or__<tool>` and attach over the same local IPC. It has **three
tools**, and the rule for what is allowed to be one of them is that the CLI
cannot do the same thing in one call:

| MCP tool | What it is for |
|---|---|
| `project_status` | `project summary` merged with `session describe`, so the name, ids, revision, dirty flag and project file arrive together |
| `timeline_overview` | `timeline tracks` with each track's clips resolved, plus `timeline settings` and `timeline markers`, in one read that pages per track |
| `run_cli` | any `or` verb, with `args` as the argument list; attach and JSON flags are added |

Every other operation is a CLI verb and only a CLI verb. There is deliberately no
`insert_clip`, `set_canvas` or `export_start` tool: each was a second description
of a verb that already existed, kept two argument shapes in step by hand, and
carried no capability the verb lacked. The count went from thirty-nine tools to
three for that reason, and the surface an agent reads (`tools/or commands`,
`or --help`) is the same surface the app uses, so a verb cannot exist in one
description and not the other.

A nested verb answers `--help` with its own usage line —
`or timeline insert-clip --help` prints that verb's flags, not the whole block.
The line is selected from the same static usage block by whole-word prefix, so
there is no second table to keep in step, and a verb the CLI does not have says
`no help for `or …`` and exits 2 rather than dumping every other verb.

A word `or` does not take is refused in one screen, and the answer names the verb
that was meant: `or projet` prints `unknown command: projet`, then
`did you mean `or project`?`, then the twenty words `or` takes — 283 bytes, against
the 18 831 it used to print by appending the whole usage block after one line. That
list comes out of the usage block itself (`bootstrap_words()`), so it cannot drift
from the block it stands in for, and a word after a verb is called an argument while
a flag before one is called an option rather than both being called commands.

`run_cli` refuses to pass `--attach` or `--json`, because it adds both: a caller
that supplied its own could attach somewhere else than the session it is talking
to. The server attaches through the *pointer* when it was started with
`--pointer`, not through the descriptor inside it, because the CLI reads
app-level facts — the motion library, the project path — from the pointer, and a
verb that needs one of those fails without it.

Times accept exact `NUM/DEN` seconds or decimal seconds. Neither surface can
write project files directly, read arbitrary paths through IPC, or run shell
commands through the IPC boundary.

## 3D scenes, matting and beats from chat (2026-12-19)

The Assistant reaches the same host capabilities as the app: `or 3d` scaffolds,
authors (`object-list|add|update|remove`, `material-set`, `camera-set`,
parametric geometry and hierarchy via structured JSON including booleans,
subdivision and transforms), directs shots (`shot-add` with relative tracking,
dolly, orbit, crane, pan, tilt, close-up and wide moves that expand into camera
keyframes; `shot-list`), previews storyboards (`preview-sheet` with per-shot
frames and a labelled contact sheet), reviews rendered frames and continuity
(`review`: exposure/contrast, focus framing, shot coverage, motion teleports,
cut object/lighting continuity and optional manifest validation), imports models (glb/gltf/obj/stl/ply native; fbx
via the optional Blender converter; usda/usdz through the built-in text USD
preview-surface importer; explicit limits for USDC, compressed USDZ, unborn
Alembic and unsupported extensions; dependency copying and `inspect-model`
reporting kept data and every missing dependency/warning), validates, renders
multi-angle previews (`render-views`), compares scene states
(`diff --before --after`) and adds/updates live `or.scene3d/1` media and clips.
For semantic modelling, objects carry a `role` tag and `or 3d manifest-validate
--file SCENE --manifest M.json --json` checks a structured
`or.component-manifest/1` document against measured geometry/material facts
(required/optional parts, counts, parent/ancestor relations, size/ratio/span
bounds and material/texture properties), returning structured errors/warnings
with matched object ids. The workspace guide documents the brief → asset sourcing → compose/animate →
direct shots → preview-sheet → review/iterate → project/export workflow so
weaker models get a structured scaffold and stronger models retain full
geometry/material/camera control. The `3d` scene schema stores `brief` and the
ordered `shots` plan in the same document, so directing and continuity intent
travel with the live scene in the Authoring Bundle. Model `or 3d`/timeline edits stay ordinary project state; `or timeline
set-clip-visual --background-removal u2netp|isnet-general` applies genuine alpha
matting (not a chroma key) with host-installed verified models, and `or timeline
detect-beats` runs Beat This! (or the BananaV comparison) on real audio and
writes timeline markers. Workspace guides describe these verbs and the quality
bar; CLI and bridge remain one validated command path, so an Assistant edit is
previewable, editable and exportable in both desktop and served web UI. When the
active harness model declares image input, `read_image` returns real screenshots
and native preview frames for visual review; when the model route does not, the
assistant must say so and rely on CLI/layout checks instead of claiming visual
approval.

The 2026-12-19 Assistant-led rerun sent the verbatim Cinematic Showcase brief
from the built desktop app's Assistant panel (vision-capable model, Agent
workspace). Its first run was retained after crashing at 13:43:55 on rapid CLI
mutations; the crash was traced to the Linux viewer texture plugin returning
`FALSE` without a `GError` and fixed. The corrected rerun on a fresh project
built 8 tracks / 98 clips / 32 media / 18 caption clips and exported a
186.005 s 1920×1080 30 fps H.264/AAC showcase through OR; transcript, tool calls,
screenshots, recordings, project snapshots and both final runs are preserved in
`cinematic-showcase-2026-12-19/evidence/` (local-review-only assets).

## MotionScene from chat

`motion publish` is the code-to-video path. The agent writes or chooses a
source file in the workspace, the app materialises it with the deterministic
MotionScene renderer and its own FFmpeg encoder, then the same call imports the
video and inserts an ordinary, editable clip. No provider or network call
happens during rendering. The clip behaves like any other media clip: trim,
split, move, export, and save/reopen. The workspace Motion guide documents
`tools/or motion validate|inspect|evaluate|from-code|render|publish` and the
scene scaffold, so an agent checks a scene with the CLI before paying for a full
materialisation. `or motion publish` performs the whole path (library save,
render, import, insert) through ordinary validated commands; `materialize` only
writes a file.

## Script, narration, captions and music from chat

The installed workspace carries the production tools, and its `AGENTS.md`
routes them through `docs/script-and-voice.md` and `docs/audio-prep.md`:

- `tools/voiceover.mjs` validates an `or-assistant-script`, speaks each scene
  with the macOS `say` voice, measures the real WAV duration, writes a timing
  manifest and SRT, and with `--apply` imports the WAVs, places them on an audio
  track and applies the captions. The voice is the one saved in **Settings →
  Narration** (written to `narration-settings.json` and read through the
  workspace pointer), then the first installed Vietnamese voice; the tool has
  no product-level voice constant. This is the offline narration path; nothing
  leaves the machine and no model is downloaded.
- `tools/music.mjs` synthesises a quiet, royalty-free background bed. `--prompt`
  takes a Vietnamese or English sentence and reads it with the same interpreter
  as the in-app dialog (mood, tempo, length, drums), printing the same readback
  and `plan.notes`; explicit `--mood`, `--tempo`, `--duration` and `--seed` still
  win. It is deterministic per seed and has no network path.
- `tools/or media clean-audio --source <file> --out <file>` reduces noise in one
  file and writes another; the agent imports the result as its own item, and the
  app's **Clean up Audio** menu action does the same in one step. The algorithm
  is in the process (`or_media::denoise`), so the floor it measures and the
  reduction it applies are the same code on every host and no helper program is
  started. The `--json` report's `chain` field names what actually ran —
  `or_media::denoise` here, `afftdn=nf=…:nr=…` only on a host that still reaches
  the helper — because a report that named an FFmpeg filter for a run that never
  invoked one is a measurement nobody can act on. The result is written one chunk
  at a time and the decoded source is released before the write, so a long
  recording is not held in memory twice: measured on a 5-minute stereo WAV, peak
  memory fell from 303 MiB to 249 MiB with no change to the output beyond
  rounding. Recording a take and picking a speech model stay app-only.
- `tools/or captions transcribe --media <id>` runs the app's **selected** local
  multilingual whisper model (Vietnamese and English are detected automatically)
  and returns bounded cues; `tools/or timeline import-captions` applies a
  reviewed SRT/WebVTT as an editable caption track. This is the "captions from
  existing audio" path. The user picks Base/Small/Medium/Large v3 Turbo in the
  app; the CLI and MCP tool reuse that choice rather than starting their own.

Narration derived from a written script and captions derived from transcription
are different claims: the agent must say which one produced the result. Every
project write still goes through a validated command, and `--apply` leaves the
project unsaved for review.

## Transcript and permissions

- The transcript keeps user prompts, streamed assistant text, collapsible
  reasoning, tool cards with queued/running/done/failed state and expandable
  output, errors and notes. Text and code carry a Copy action instead of a
  selection gesture recognizer, so one-finger touch drags always scroll the
  transcript; replies render fenced code as monospace blocks.
- The editor publishes the selected clip and playhead as prompt context, so
  "this clip" and "here" refer to what the user sees.
- ACP permission requests render inline with the harness's own options. **Allow
  tool calls without asking** is an explicit opt-in in Assistant settings.
- Stop cancels the turn; new conversation opens another ACP session in the same
  harness process. The conversation picker lists, switches, renames and deletes
  sessions, and a browser page replays a session's retained host transcript after
  reload (process-scoped; history is bounded to 1,000 events per session).

## States

`idle`, `connecting`, `ready`, `error`, `stopped`. Every failure names what is
missing and offers retry or settings. The model picker is disabled until the
session advertises options. Usage shows context tokens when the harness reports
them. Android has no assistant: the desktop process boundary is explicit.

## Bounds

- Prompt text is capped at 16,000 characters. Native transcripts are in-memory
  only; the Web host retains up to 1,000 events per session for replay until the
  host process ends.
- CLI and MCP pages are bounded (100 items); the agent must page rather than load
  an unbounded timeline.
- `--attach` accepts the endpoint descriptor or a session pointer such as the
  workspace `project.json`; a pointer is re-read on every call, so a project
  switch never leaves a stale descriptor behind.
- Materialisation keeps the MotionScene frame bound (200,000 frames) and writes
  one persistent file; the caller chooses or inherits a project-adjacent
  `generated/` path.
- The descriptor grants owner-only local access; the session pointer contains
  paths, never the auth token.
- The transcription request is a runtime proposal, not an edit: it never bumps
  the project revision, is bounded to four hours of audio and 10,000 cues, and
  the model is downloaded only after consent.

## Gaps

- No Android assistant; the served Web page reaches the host's Assistant, not a harness started in the browser.
- No automatic persistent native harness session across an app/host restart
  remains; native sessions and the Web host's retained transcripts stay
  process-scoped. Project-scoped neutral history is packaged separately inside
  the project file through `or project session import` (merge-by-default,
  redacted credentials, no hidden reasoning), and survives copying the project
  to another machine; it does not assume a provider session can be resumed.
- No image/audio prompt attachments.
- No review-before-apply diff for edits; permissions and undo are the safety net.
- The agent can call `undo`, but there is no grouped "revert this turn".
- No in-panel model catalog editing; it reflects the harness configuration.
- Provider credential setup stays in DeepSeek Harness, not in OR.
- The MCP server is two merged reads plus `run_cli`, not a second CLI, and it is
  still a process per call that only works while the app session is running.
  Prefer `tools/or` when it can attach.
- Narration quality is the installed system `say` voice, a configured cloud
  provider, or a local speech server. The voice is selectable and previewable in
  Settings → Narration; ElevenLabs and Azure keys are stored in the keychain, and
  an ElevenLabs personal voice can be created from a recorded WAV sample with an
  explicit consent checkbox. The Audio tool's Generate voiceover dialog also
  offers **Local server**: any OpenAI-compatible speech endpoint on loopback
  (for example VieNeu-TTS, Apache-2.0) needs no key, and a 3–8 s reference clip
  can be enrolled as a cloned voice the app then narrates with. The server field
  is authoritative: an edited URL is probed before generating, and a server that
  does not answer fails with its own message instead of falling back silently.
  The Generate voiceover dialog also owns the server lifecycle: it lists the
  local engine catalog, downloads and installs an engine on first use, starts and
  stops it in-app, and streams the engine log beside the health state. The
  catalog ships VieNeu-TTS as the Vietnamese default and a custom
  OpenAI-compatible entry whose start command is user-supplied, so Kokoro,
  Chatterbox, Piper wrappers or another language are not blocked by a hardcoded
  engine. The engine stays a separate loopback process; only the terminal step is
  removed. On the served Web page the Generate voiceover dialog's installed-voice
  picker lists a reachable local engine's voices (prefixed `Local · `) and synthesizes
  them through the host; its Local speech engine panel lists, installs, starts and
  stops the host-owned engine, streams its log and offers the custom start command.
  The page also accepts a browser-chosen reference clip in that panel and enrols it
  as a cloned `Local · ` voice after the rights acknowledgement; when the host engine
  is healthy the new voice can be selected in the installed-voice picker and narrates
  through the host. The host returns the stored reference clip to the engine when the
  voice list is read after an engine restart, so the page's picker offers a clone the
  engine forgot without uploading it again. Cloud providers remain desktop
  actions; **Record voice…** records in the browser and the host imports the take into
  the project, as recorded in
  [the recording receipt](../evidence/2026-12-16/the-page-records-a-take.md). See
  [the local-engine receipt](../evidence/2026-12-16/the-host-owns-the-local-engine.md)
  and [the voice-enrolment receipt](../evidence/2026-12-16/the-page-enrols-a-voice.md).
  On the desktop window, enrolment lives in the server process, so a restart forgets
  the cloned voice;
  the dialog keeps the clip path, recognises a missing-voice answer (404/400 or
  voice-worded text), re-enrols once and retries that clip. The clip is uploaded
  unchanged, so its multipart part declares its real format (WAV, MP3, FLAC, OGG
  or M4A) instead of claiming WAV for every reference; a server that decodes by
  the declared type therefore accepts any clip the picker offers. Generating a
  line and pressing Preview take the same path, so a voice that heals while
  generating also heals while auditioning. Enrolment asks the
  same rights acknowledgement the cloud clone consent asks, and refuses to enrol
  until it is checked. The automatic re-enrolment is a clone too, so it needs the
  acknowledgement still on record and a clip to enrol: without either, the run
  stops and asks for the acknowledgement rather than re-cloning, and a
  re-enrolment records the new voice id and clip without writing consent itself.
  The offline `tools/voiceover.mjs` path still uses the system voice.
- Beat markers can now be detected on the host and added through
  `timeline detect-beats` (Beat This! default, BananaV comparison), but automatic
  beat-synced trims/transitions and per-scene ducking are still manual; the user
  adjusts clip gain and transitions by hand.
- `--apply` reports a placed track and caption count but has no per-step undo
  group; review before saving.

## Where

- `apps/or_app/lib/assistant/` — ACP client, controller, settings, panel
- `apps/or_app/lib/assistant/agent_workspace.dart` — installed workspace and its runtime files
- `apps/or_app/lib/screens/editor_shell_preview_screen.dart` — right-rail tabs
- `crates/or_cli/src/commands.rs` — CLI verbs and session-pointer attach
- `crates/or_cli/src/mcp.rs` — `or mcp` fallback tools
- `crates/or_core/src/application/types.rs` — `ApplicationRequest` and its
  `MotionMaterialize` and `Transcription` variants
- `crates/or_core/src/application/mod.rs` — `TranscriptionRequest` and
  `TranscriptionResponse`
- `crates/or_ipc/src/live_host.rs` — runtime handler traits and routing
- `crates/or_app_bridge/src/preview.rs` — materialisation handler
- `crates/or_app_bridge/src/transcription.rs` — local transcription job and model store
- `tooling/or-agent-workspace/tools/voiceover.mjs` — offline narration, timing and captions
- `tooling/or-agent-workspace/tools/music.mjs` — generated background bed, prompt or flags

## Related

- [agent-workspace.md](agent-workspace.md)
- [workspace-ui.md](workspace-ui.md)
- [motionscene.md](motionscene.md)
- [control-plane.md](../architecture/control-plane.md)
- [security-boundaries.md](../architecture/security-boundaries.md)
- [../specs/features/assistant/spec.md](../specs/features/assistant/spec.md) — the normative contract this document describes

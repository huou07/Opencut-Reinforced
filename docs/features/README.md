# Features — routing

Last reviewed: 2026-12-16

Scope: where to read about a user capability. A feature document explains what a
capability is, how to use it and where its parts live; the normative contract is
the matching spec in [specs/features/](../specs/README.md). Read the feature
document first for orientation, then the spec before changing behaviour.

## Timeline and editing

| Name and purpose | When to read | Filepath |
|---|---|---|
| Editing — tracks, clips, exact-time commands, selection, snapping, undo, gestures | You are changing any timeline edit, command, history entry or editing interaction | `docs/features/editing.md` |
| Editing specification — model, command set, invariants, acceptance criteria | Before changing editing behaviour, or reviewing an edit against its contract | `docs/specs/features/editing/spec.md` |
| Effects, colour and audio controls — transforms, closed effect set, colour, gain/pan | You are changing clip visual settings, effects, transitions or audio parameters | `docs/features/effects-audio.md` |
| Effects and audio specification — bounds, keyframes, ducking and the noise gate | Before changing a visual setting, a keyframe rule or an audio parameter | `docs/specs/features/effects-audio/spec.md` |
| Text and captions — text clips, captions, SRT/WebVTT, shared text path | You are changing titles, caption clips, subtitle interchange or text rendering | `docs/features/text-captions.md` |
| Captions and text specification — formatting bounds, import/export refusal codes, transcription provenance | Before changing a text field, a subtitle round trip or a transcription path | `docs/specs/features/text-captions/spec.md` |

## Media and playback

| Name and purpose | When to read | Filepath |
|---|---|---|
| Media library — import, supported profile, library surface, thumbnails, waveforms | You are changing import, library listing, removal, relink or generated previews | `docs/features/media-library.md` |
| Media import specification — admission matrix, refusal codes, batch behaviour | Before changing import or a probe refusal | `docs/specs/features/media-import/spec.md` |
| Preview and playback — timing contract, transport, runtime behaviour, pacing | You are changing the viewer, transport, seek/scrub, frame step or sequence rate | `docs/features/preview-playback.md` |
| Preview and playback specification — transport rules, pacing and seek requirements | Before changing anything a user can observe while watching | `docs/specs/features/preview-playback/spec.md` |

## Export and render

| Name and purpose | When to read | Filepath |
|---|---|---|
| Export — profiles, job behaviour, staging and failure semantics, validation | You are changing export, an output profile, progress/cancel or an interchange format | `docs/features/export.md` |
| Export specification — profile, encoder ladder, destination safety, evidence rules | Before changing an encoder choice, a profile or the writer | `docs/specs/features/export/spec.md` |
| Encoder and writer specification — conversion pipeline, codec options, byte identity | You are changing frame conversion, encoder options or muxing | `docs/specs/components/encoder/spec.md` |
| Renderer and compositor specification — layers, readback layouts, parity floor | You are changing compositing, colour handling or preview/export agreement | `docs/specs/components/renderer/spec.md` |
| Decoder specification — exact-time frames, generations, cancellation, budgets | You are changing seeking, decode sessions or frame validity | `docs/specs/components/decoder/spec.md` |
| Audio mixer specification — block deadline, chunk lookup, resampling, underruns | You are changing mixing, audio timing or the device callback | `docs/specs/components/audio-mixer/spec.md` |

## Project and workspace

| Name and purpose | When to read | Filepath |
|---|---|---|
| Project lifecycle — create, open, save, reopen, recover, relink, recent projects | You are changing project opening, saving, recovery, conflicts or relinking | `docs/features/project-lifecycle.md` |
| Project lifecycle specification — save, recovery, conflict and migration contract | Before changing anything that can lose work | `docs/specs/features/project-lifecycle/spec.md` |
| Remote web surface — the embedded server, the page's project lifecycle, host tools, local speech voices, engine controls, browser voice enrolment, browser voice recording, generated music, PNG-sequence ZIP download and remaining gaps | You are changing the toggle, the served page or a route behind it | `docs/features/remote-web-surface.md` |
| Workspace and UI shell — shell slots, editor layout, interaction rules | You are adding or moving any control, panel, menu, shortcut or compact layout | `docs/features/workspace-ui.md` |
| Workspace and UI specification — shell, library, settings, guided mode and interaction rules | Before changing a user-visible surface or a shell preference | `docs/specs/features/workspace-ui/spec.md` |
| Templates — project formats, edit styles, creative directions, plan review | You are changing a template, a style's pacing rules or the Library's template surface | `docs/features/templates.md` |
| Templates specification — the three kinds, review and apply rules | Before changing a template kind, a pacing rule or the apply path | `docs/specs/features/templates/spec.md` |

## Assistants and motion

| Name and purpose | When to read | Filepath |
|---|---|---|
| Assistant panel — ACP harness connection, MCP editing tools, panel states | You are changing the assistant panel, its harness overlay or `or mcp` tools | `docs/features/assistant.md` |
| Assistant specification — ACP contract, states, bounds, mutation vs runtime split | Before changing the assistant transport, its settings or its bounds | `docs/specs/features/assistant/spec.md` |
| Assistant plans — the `or.edit-plan/1` document and how approved shots become clips | You are changing how an agent's cut enters the timeline, or the plan schema | `docs/features/assistant-plans.md` |
| Assistant plans specification — plan schema, validation and write rules | Before changing the plan document or the write path | `docs/specs/features/assistant-plans/spec.md` |
| Agent workspace — the app-installed workspace, its routing, guides, skills and tools | You are changing what the assistant reads or runs by default | `docs/features/agent-workspace.md` |
| Agent workspace specification — install, versioned refresh, project binding and bounds | Before changing the workspace tree, the bundle or the session binding | `docs/specs/features/agent-workspace/spec.md` |
| MotionScene — declarative code-to-video contract, evaluator, materialisation | You are working on deterministic scenes, the Motion panel or motion CLI verbs | `docs/features/motionscene.md` |
| MotionScene specification — document, bounds, deterministic raster path | Before changing the scene schema, a bound or the materialisation path | `docs/specs/features/motionscene/spec.md` |
| Motion assets — parameterised scene/fragment assets, classification, the library store | You are working on reusable motion assets or the motion library | `docs/features/motion-assets.md` |
| External tools — companion catalog, probe states, Settings and CLI surfaces | You are adding or changing a companion tool, its detection or launch path | `docs/features/external-tools.md` |
| Companion tools specification — catalog states, spawn bounds, provenance | Before changing a tool entry, a probe, a run or an output rule | `docs/specs/features/external-tools/spec.md` |
| Installed workspace catalogue — the index the assistant reads inside the shipped workspace: guides, skills, tools and templates | You are changing what the installed assistant workspace contains, or adding a guide, skill, template or tool to it | `tooling/or-agent-workspace/AGENTS.md` |

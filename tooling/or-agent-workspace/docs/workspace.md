# Workspace and bounds

Scope: what this folder is, which files the app owns, where work goes, and what
an agent must not touch. Project mechanics are in
[project-safety.md](project-safety.md); surface choice is in
[cli-first.md](cli-first.md).

## What this folder is

The app installs this workspace at `<application support>/agent-workspace`
(`~/Library/Application Support/io.github.huou07.orApp/agent-workspace` on macOS)
when the assistant uses the **Agent workspace** mode. `AGENTS.md`, `docs/`,
`.agents/`, `tools/` and `templates/` are framework files: they come from the app
bundle and are replaced when its version changes. `work/` and `scenes/` are yours.

## Layout

| Path | Holds |
|---|---|
| `AGENTS.md` | the routing index; the only rule file |
| `docs/` | one guide per operating concern |
| `.agents/skills/` | task skills the harness can load |
| `tools/` | `or`, the CLI bound to this build, and the offline helper scripts |
| `templates/` | the video pipeline, the long-form story and the style packs |
| `scenes/` | `.ormotion.json` sources you author |
| `work/` | scripts, voiceover, music, captions, renders, notes; never project state |
| `project.json` | desktop-window pointer to the live project and app folders |
| `project.web.json` | served-web-session pointer to its live project and app folders |
| `or-cli.json` | app-written path to the `or` binary |
| `.or-workspace.json` | installed bundle version, content fingerprint and file manifest |

## Runtime files

`project.json` (desktop window) and `project.web.json` (served web session) carry
`version`, `project_name`, `project_path`, `descriptor_path`, `app_support_path`
and `motion_library_path`. The pointer is the one named by your session: a desktop
window owns `project.json`; a served web page owns `project.web.json`. Where these
guides write `--attach project.json`, a served web session uses
`--attach project.web.json`. `tools/or ... --attach POINTER` follows
`descriptor_path` to the running app, so the same command keeps working when
another project opens. `or-cli.json` records the executable `tools/or` wraps.
`.or-workspace.json` is the installer manifest.

These files are written by the app on connection. Do not edit, move or delete
them; reconnect the assistant to have them rewritten. `tools/or` is regenerated
on every connection, so never copy it into a script.

## Working folders

- `work/scripts/` — `or-assistant-script` JSON.
- `work/voiceover/` — WAVs, `manifest.json`, `captions.srt`.
- `work/music/` — generated beds.
- `work/captions/` — SRTs from transcription or editing.
- `work/renders/` — materialised scene files before insertion.
- `scenes/` — scene sources, not renders.

Files under `work/` are not project state until imported. Pass absolute paths to
`media add`; do not move or delete a source after importing it.

## Workspace modes

- **Agent workspace** (default) — the installed folder above, with the session
  pointer (`project.json` on desktop, `project.web.json` on a served page) and
  `tools/or`.
- **Project folder** — the harness starts in the project's own folder so file
  tools can see the media. The framework stays in the app-support agent workspace
  and no runtime files are written into the project directory; it has no
  `project.json` or `tools/or`.
- **Choose a folder** — a path the user picks; the harness starts there and no
  runtime files are written into it.

A workspace without `project.json` or `tools/or` cannot attach the CLI. Reach the
project through `mcp__or__run_cli` and tell the user that switching to **Agent
workspace** in the assistant settings gives the session the CLI and AGENTS.md
routing.

## Bounds

- Never edit a `.orproj` file, anything inside the project directory, or a path
  named in `project.json`.
- The CLI covers every project edit, including playback rate, reverse, freeze,
  clip audio, group moves, effects, transitions and the sequence canvas; title,
  caption and clip styling is `timeline set-text` / `timeline set-clip-visual`.
  Export runs through `tools/or export`, which needs the running app. App-only:
  microphone recording, cloud voices and the speech-model picker.
- Project mutations are one stream at a time. File-only renders may run in
  parallel; see [motion-production.md](motion-production.md).
- Framework files are app-owned and can be replaced. Keep durable notes and
  outputs in `work/`.

## Refresh and drift

A bundle version or content-fingerprint change refreshes every framework file,
restores missing ones and deletes nothing. `.or-workspace.json` records both the
version and the fingerprint of the installed guides. If `AGENTS.md` or a guide
looks older than this install, compare `.or-workspace.json` with the app build and
reconnect; do not hand-patch a framework file as a long-term fix.

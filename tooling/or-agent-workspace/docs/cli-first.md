# CLI-first operation

Scope: which surface answers a read or a change, in what order, and what to do
when a call fails. Layout is [workspace.md](workspace.md); timeline mechanics are
[timeline-editing.md](timeline-editing.md).

## Default surface

`tools/or` is the default for every project read and mutation. It goes through the
same validated command path as the editor, so it cannot write a state the app
would reject. Do not pipe a failing verb through `tail`/`head`: that can cut the
JSON error message (the reason and the allowed range) out of the output.

Time arguments accept exact `NUMERATOR/DENOMINATOR` or decimal seconds (`2.5`);
page limits are bounded — pass `--offset` while the result says there is more.

| Need | Surface |
|---|---|
| Project state, tracks, clips, markers, media | `tools/or project summary`, `session describe`, `timeline ...`, `media list` |
| Any timeline or library mutation | `tools/or ... --attach project.json` (desktop; a served web session uses `project.web.json`) |
| Clip transforms, effects, audio, speed, canvas, shutter, group moves | `tools/or timeline set-clip-visual\|set-clip-audio\|set-clip-playback`, `set-canvas`, `set-shutter`, `move-clips` |
| Render the sequence to a file | `tools/or export start\|status\|cancel` |
| Subtitle sidecar | `tools/or captions export --out FILE.srt\|.vtt` |
| One media item's metadata | `tools/or media get --id MEDIA_ID` |
| Render a scene to a file | `tools/or motion materialize` (no project change) |
| Render, import and insert a scene | `tools/or motion publish` |
| Motion asset library | `tools/or motion asset ...` |
| Transcription of existing audio | `tools/or captions transcribe` |
| Read scene composition | `tools/or motion layout --file --at` |
| Offline narration, music, scaffold | `tools/voiceover.mjs`, `tools/music.mjs`, `tools/motion-scaffold.mjs` |
| The whole timeline in one read | `mcp__or__timeline_overview` (pages each track for you) |
| Project state **and** dirty flag in one read | `mcp__or__project_status` |
| Any verb when `tools/or` cannot attach | `mcp__or__run_cli` |

`tools/or commands` and `tools/or queries` print the exact surface; trust them
over a remembered verb list. Every id they print can also be INVOKED as written —
`tools/or timeline.clip.insert …` runs the same verb as `tools/or timeline
insert-clip …` — so a planner may pass an id straight through instead of translating
it, and `tools/or <id> --help` answers that verb's own usage line.

## Order of work

1. Confirm the pointer: `tools/or project summary --attach project.json --json`.
2. Read the smallest state the task needs (tracks, clips, media, scene layout).
3. Apply one mutation and read the result.
4. Save once at the end with `project save`, unless the user asked to review.

Do not write blind: every mutation needs real ids and times from a read in this
session. Do not chain mutations whose inputs depend on the previous result in one
parallel burst.

## Parallelism

Reads and file-only renders can run together. Project mutations are serial because
each one advances the project revision; two concurrent mutations race and one is
refused. Run renders in parallel, then import and insert sequentially.

## MCP: three tools, not a second CLI

The MCP server has exactly three tools, and none of them duplicates a verb:

| Tool | What the CLI cannot do in one call |
|---|---|
| `mcp__or__project_status` | project summary **and** the live dirty flag together |
| `mcp__or__timeline_overview` | every track with its clips, plus markers, in one read |
| `mcp__or__run_cli` | reach any `or` verb when `tools/or` cannot attach |

There is no MCP tool for inserting a clip, setting the canvas or starting an
export, because those are CLI verbs and a second description of a verb drifts
from the first. Prefer `tools/or` while it works — one process instead of a tool
round-trip — and reach for the MCP readers when you want one call instead of
many, or when the workspace has no `project.json` to attach through.

When a call runs over MCP, say so: the project history should not be a mystery.

## Failures

A refused command is an answer, not a transient error:

1. Read the error code and message.
2. Check [troubleshooting.md](troubleshooting.md) for the known cause.
3. Fix the input (id, time, track state) and retry once.
4. If it fails again, stop and report the verb, the code and the current state.

Never loop on the same call, never fake an edit with a different verb, and never
claim a change no read confirmed.

## Evidence

After a mutation, read the affected track or clip back. After a save,
`session describe` must report `dirty: false`. Report ids, tracks and exact times,
not just "done".

# Thirty-nine MCP tools became three, and the reason is the CLI

Date: 2026-11-17
Revision: `b99cc241` (the tree this was measured and changed on)

## The rule the mission states

> **CLI cover được thao tác nào thì không giữ MCP tool trùng thao tác đó chỉ để bọc
> lại cùng một command.**

> Không xóa những MCP capabilities độc nhất đang cần thiết chỉ vì tên của chúng
> trông giống một CLI command.

So the work is not "delete tools". It is: decide, per tool, whether the CLI can do
the same thing, and delete only the ones where it can. That decision needed
measurement, because a tool that *looks* like a wrapper can be doing two CLI calls
plus a merge.

## How each tool was classified

Every tool body in `crates/or_cli/src/mcp.rs` was counted for calls into
`run_or`/`run_or_owned` (the CLI subprocess) and for calls into the local helpers
that do real work (`media_duration`, `track_end`, `first_video_track`,
`motion_library_root`, `default_motion_output`):

| Tools | Shape | Verdict |
|---|---|---|
| 29 tools | exactly **one** `run_or` call — argument renaming only, and three of them (`save`, `undo`, `redo`) were a single line in the dispatch table | duplicate — removed |
| `project_status` | 2 CLI calls (`project summary` + `session describe`) merged, plus the pointer's `project_path` | keep: the CLI has no verb that answers both |
| `timeline_overview` | 4+ CLI calls, one `timeline clips` **per track**, merged with settings and markers | keep: the CLI cannot return one timeline in one call |
| `run_cli` | any verb | keep: the escape hatch, and the only way to reach a verb from a session with no attachable pointer |

The 29 single-call wrappers were: `media_list`, `save`, `undo`, `redo`,
`add_media`, `add_track`, `insert_clip`, `insert_text`, `move_clip`, `trim_clip`,
`split_clip`, `duck_music`, `delete_clip`, `set_frame_rate`, `add_marker`,
`captions_transcribe`, `media_get`, `set_canvas`, `set_clip_visual`,
`set_clip_audio`, `set_clip_playback`, `add_keyframe`, `clear_animation`,
`move_clips`, `captions_export`, `export_start`, `export_status`,
`export_cancel`, `tools_list`, `tools_check`, `tools_provenance_read`,
`tools_provenance_write`.

Seven tools needed a closer look, because one CLI call is not the same as one
behaviour:

| Tool | What it added beyond the verb | Verdict |
|---|---|---|
| `insert_clip` | read the media duration when the caller omitted one | removed — `timeline insert-clip` **refuses** without `--duration` on purpose, so filling it in was the tool deciding an edit for the person. `media list` gives the duration |
| `set_canvas` | mapped `clear: true` to `--clear` | removed — the flag is already that |
| `motion_insert_scene` | 146 lines, 3 CLI calls; resolved the first video track and its end time | removed — `or motion publish` performs the identical path (validate, library save, render, import, insert) in one verb, and the workspace persona already named it the default |
| `motion_asset_list` | opened the library directly, renamed `count`→`total` | removed — `or motion asset list` pages the same entries |
| `motion_asset_insert` | instantiated a library asset | removed — `or motion asset insert` exists |
| `motion_asset_save` | parsed a **scene** and built the asset envelope itself | **a real gap** — see below; the CLI gained the capability |
| `tools_list`, `tools_check` | companion probes | removed — `or tools list` and `or tools check <id>` exist; `run_cli` reaches both |

## The gap the dedup exposed

`or motion asset save --file` took only an *asset document*. The MCP tool took a
**scene** and wrapped it, which is what a person actually has after writing a
`.ormotion.json`. Removing the tool without fixing the verb would have made the
product worse, so the verb now accepts either: it tries the asset parser, and on
failure parses the file as a scene, validates it, refuses one with image assets
(the library cannot carry them), and builds the same document `motion publish`
builds. Both paths now go through one `scene_asset_document` builder instead of
two copies of the same fourteen fields.

## Two defects the change surfaced

**1. The server attached through the descriptor, not the pointer.** With a
`--pointer` start, `run_or_owned` passed the *descriptor* path to `--attach`. That
worked while each tool resolved app-level facts itself; the moment verbs went
through `run_cli`, `motion asset list` answered
`INVALID_ARGUMENTS: … records no motion library; pass --library PATH`, because the
CLI reads `motion_library_path` from the **pointer**. `attach_path()` now returns
the pointer when there is one.

**2. A wrap hid a shape difference.** The MCP `motion_asset_list` renamed the
CLI's `count` to `total`. Deleting the wrapper made the test assert `total` and
fail — correctly: one surface should have one shape. The test now reads `count`.

## What the surface looks like now

```
tools/list → ["project_status", "run_cli", "timeline_overview"]
```

`crates/or_cli/src/mcp.rs` went from 1971 lines to 515, and every edit an agent
makes is a verb the app itself uses, so a verb cannot exist in the agent's
description and not in the product's.

## Lanes, and one proven able to fail

In `crates/or_cli/src/mcp.rs`:

- `the_tool_list_is_the_cli_plus_what_the_cli_cannot_express` — asserts the exact
  three names and each schema. **This is the guard against regrowth**: adding a
  fourth wrapper tool fails it.
- `a_removed_tool_is_not_reachable_by_name` — calls eight removed names and
  requires each to answer `unknown tool`. **Proven red** by re-adding
  `save => self.run_or(&["project", "save"])`: it then reported
  `save answered instead of refusing: no descriptor is configured`.

Integration (`crates/or_cli/tests/mcp.rs`, 5 lanes, all passing) now drives every
edit through `run_cli` — `timeline add-track`, `insert-text`, `add-marker`,
`set-canvas`, `add-keyframe`, `clear-animation`, `project save`, `motion asset
list|save|insert`, `captions transcribe`, `captions export`, `export start`,
`tools provenance write|read` — so the tests assert the surface that survives
rather than the one that was removed.

## Docs updated with the change, not after it

`docs/features/assistant.md` (the mirror table became the three-tool table plus
the reasoning), `docs/features/motionscene.md`, `docs/features/motion-assets.md`,
`docs/adr/0010-motion-assets-and-reusable-library.md` (annotated — an ADR records
what was decided then, so the entry says what replaced it), the assistant persona
in `apps/or_app/lib/assistant/assistant_settings.dart`, and six files in
`tooling/or-agent-workspace/` including the rebuilt
`apps/or_app/assets/agent_workspace/bundle.json` (`node build.mjs`, `npm test`
clean, zero stale `mcp__or__insert_clip` / `mcp__or__motion_insert_scene` strings).

## What this does not do

- No MCP resources, subscriptions or notifications. The server still speaks
  `tools/list` and `tools/call` only, so there is no protocol-level capability
  being duplicated *or* offered.
- No progress streaming for a long render; `run_cli` returns when the verb does.
- The `or tools start|status|stop` process-manager verbs are **not** reachable
  through `run_cli` (it always adds `--attach`, and those verbs take none). That is
  a CLI gap, not an MCP one — nothing lost, since the CLI is where they live.

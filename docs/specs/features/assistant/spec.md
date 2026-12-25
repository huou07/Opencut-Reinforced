# Specification — Assistant panel

Status: READY
Last reviewed: 2026-12-24

Scope: the in-editor assistant — how OR starts and supervises a local ACP
harness, what the agent may change and through which surface, the states the
panel must show, and the bounds on prompts, pages and runtime requests. It does
not govern the installed workspace's contents
([agent-workspace spec](../agent-workspace/spec.md)), the plan review workflow
([assistant-plans spec](../assistant-plans/spec.md)) or the IPC transport
([architecture spec](../../architecture/spec.md) R9–R13).

Owning documents: [assistant.md](../../../features/assistant.md) describes the
surface and the verb↔tool mapping. Rationale:
[ADR 0009](../../../adr/0009-assistant-panel-and-harness-boundary.md).
Implementation: `apps/or_app/lib/assistant/` (ACP client, controller, settings,
panel), `apps/or_app/lib/screens/editor_shell_preview_screen.dart` (rail tabs),
`crates/or_cli/src/{commands,mcp}.rs`, `crates/or_core/src/application/{types,mod}.rs`.

## Purpose

A person should be able to ask for an edit in the app and have a local agent make
it through the same validated commands a human uses, with no second editing path
and no secret leaving the machine.

## User-visible behaviour

- The Assistant is the default right-rail tab; the Inspector is optional and
  advanced. `Cmd/Ctrl+Shift+A` opens it, and the palette exposes both tabs.
- The panel shows a connection state and one action per state: new conversation,
  reconnect, settings. The header never shows a spinner without naming what is
  starting.
- A missing harness or `or` CLI produces a setup error naming the concrete fix,
  not an empty transcript.
- Prompts stream assistant text, collapsible reasoning, tool cards and errors;
  text and code are selectable.
- The selected clip and playhead are published as context so "this clip" and
  "here" resolve to what the viewer shows.
- Every edit the agent makes appears in the project's ordinary history and can be
  undone with `undo`, exactly like a human edit.

## Requirements

- **R1** OR starts the installed harness as a child process over ACP v1
  (newline-delimited JSON-RPC on stdio) and never proxies the model itself; a
  provider call made by OR outside this contract is a defect.
- **R2** The harness overlay is generated per connection from the active profile:
  the provider catalog and default provider/model are copied, the `acp` bundle
  selects it, and the persona is replaced with OR's editing contract. **No
  credential is ever written into the overlay or the workspace.**
- **R3** A missing executable, a missing `or` CLI or an unsupported harness kind
  is a setup error with the fix; the panel MUST never send a prompt into a
  session that has no tools.
- **R4** Harness detection is one platform seam: the selected kind's executable
  on `PATH` (split on `;` on Windows), per-platform install folders,
  `~/.local/bin` and the package-manager roots a GUI launch does not inherit.
  The supported kinds are DSH, Command Code, Claude Code, Codex, OpenCode,
  Antigravity (`agy acp`) and Pi (`pi-acp`), with labels that carry no `(ACP)`
  suffix. Auto-detect tries DSH → Command Code → Claude Code → Codex → OpenCode
  → Antigravity → Pi. A stored path is honoured only when its executable name
  plausibly matches the selected kind, or the kind is Custom.
- **R5** The agent's editing surface is the `or` CLI bound to this build,
  attaching through the workspace `project.json` pointer **re-read on every
  call**, so a project switch can never leave a stale descriptor. The packaged
  bundle ships the CLI beside the app executable.
- **R6** The `or` MCP server is a mirror, not a second contract: it exposes the
  same operations as first-class tools plus `run_cli`, and a verb without a
  first-class tool MUST remain reachable through `run_cli`.
- **R7** Neither surface may write a project file directly, read an arbitrary path
  through IPC, or run a shell command through the IPC boundary.
- **R8** Every mutation goes through a validated command, so it bumps
  `ProjectRevision` once, appears in history and is undoable. A runtime request
  (transcription, motion materialisation) MUST NOT bump the revision.
- **R9** Materialisation of a MotionScene happens with the deterministic renderer
  and the app's own encoder, imports ordinary media and inserts an ordinary clip;
  no provider or network call happens during rendering.
- **R10** The panel states are exactly `idle`, `connecting`, `ready`, `error`,
  `stopped`. The model picker is disabled until the session advertises options,
  and the settings it changes apply to the live session and the next connection.
- **R11** Changing the workspace starts a new conversation; the session folder
  does not follow a newly opened project.
- **R12** ACP permission requests render inline with the harness's own options;
  **Allow tool calls without asking** is an explicit opt-in, always off by
  default.
- **R13** Stop cancels the current turn; a new conversation closes the ACP session
  and opens a fresh one without restarting the process.
- **R14** Bounds: prompt text ≤16 000 characters; transcripts are in memory only
  and are never written to a project or the workspace; CLI and MCP pages are
  ≤100 items; the transcription request is bounded to four hours of audio and
  10 000 cues; materialisation keeps the 200 000-frame MotionScene bound.
- **R15** The workspace pointer carries paths, never the auth token, and the
  endpoint descriptor grants owner-only local access.
- **R16** The panel MUST work with any harness that speaks ACP v1, including
  harnesses that advertise `models` and select with `session/set_model`; a
  DSH-specific assumption outside the overlay is a defect.
- **R17** Narration from a written script and captions from a transcription are
  different claims: the panel and the tools MUST state which produced a result.

## Data model and invariants

- Connection state, the selected harness kind and any stored path, the workspace
  mode and folder, the chosen model and reasoning effort, and the
  allow-without-asking flag are local preferences; none of them is project state.
- The transcript is ephemeral. Nothing about a conversation is persisted.
- `project.json` holds `descriptor_path`, `app_support_path` and
  `motion_library_path`; it is app-written and re-read per call.
- An ACP session id exists only while the process lives; a new app session starts
  a new conversation with no history.

## Component responsibilities and contracts

- `apps/or_app/lib/assistant/acp_client.dart` owns process launch, the ACP
  handshake (30 s `initialize`, 60 s `session/new`, 10 s `session/close`, 20 s
  `session/set_config_option`, 5 s shutdown wait) and request routing.
- `assistant_controller.dart` owns state transitions, the workspace mode and the
  session pointer.
- `assistant_panel.dart` owns the transcript, the composer and the permission
  surfaces; it holds no project state.
- `crates/or_cli` owns the verbs; `crates/or_core` owns validation. The panel
  never formats a command itself.
- `crates/or_app_bridge` owns the runtime handlers behind materialisation and
  transcription.

## Errors, cancellation and recovery

- A failed handshake or session creation ends in `error` with the reason and a
  retry; a partial transcript is kept for the turn that produced it, not for the
  next conversation.
- A turn that is stopped is `stopped`, distinguishable from a failed one.
- Killing the harness must not leave the app's project session corrupted: the
  app owns the project session, not the child process.
- A stale revision returned to the agent surfaces as a rejected command with its
  reason; the agent retries against the fresh revision, and OR never retries a
  mutation automatically on the agent's behalf.

## Performance and resources

- The panel must not block the UI thread while the harness starts; connection
  work is asynchronous and each request carries an explicit timeout.
- Streaming updates are appended incrementally; the transcript does not rebuild
  the whole message list per token.
- Page bounds (R14) keep a single tool result small enough to stay well under the
  1 MiB IPC message limit.

## Cross-platform behaviour

- macOS requires the unsandboxed Developer Preview build for the child-process
  model; a sandboxed child could not read harness credentials.
- Windows and Linux use the same discovery rules with platform path separators,
  `.exe/.cmd/.bat/.com` probing and `%APPDATA%\npm`/`%APPDATA%\dsh\profiles`
  roots.
- Android has no assistant: the desktop process boundary is explicit and the
  feature is absent rather than degraded.

## Acceptance criteria

- **AC1** A configured harness connects, and the panel reaches `ready` with the
  advertised model options.
- **AC2** A missing harness shows a setup error naming the fix and no prompt is
  sent.
- **AC3** An edit requested from the panel bumps the revision once and can be
  undone with `undo`.
- **AC4** A transcription request through the panel leaves `ProjectRevision`
  unchanged.
- **AC5** Switching the project while a session is open keeps commands attached to
  the newly open project.
- **AC6** Changing the workspace starts a new conversation, and the previous
  conversation is not resumed.
- **AC7** Prompt input refuses text beyond 16 000 characters.
- **AC8** With allow-without-asking off, a permission request blocks the tool call
  until the user answers.
- **AC9** Stopping a turn ends it as `stopped` and the next prompt works without a
  reconnect.
- **AC10** No credential appears in the overlay, the workspace or the transcript.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1, AC2 | `apps/or_app/test/assistant_settings_test.dart` (14 tests), `assistant_panel_test.dart` (5) | widget |
| AC3, AC4 | `crates/or_ipc/tests/live_host.rs::motion_materialisation_is_a_runtime_request_that_never_moves_the_revision`; `crates/or_cli/tests/mcp.rs::mcp_captions_transcribe_returns_a_proposal_without_changing_the_project` | integration |
| AC5, AC6 | `apps/or_app/test/assistant_workspace_test.dart` (5), `assistant_settings_dialog_test.dart` | widget |
| AC7 | `apps/or_app/test/assistant_input_test.dart` (4) | widget |
| AC8, AC9 | `apps/or_app/test/assistant_panel_test.dart` | widget |
| AC10 | `crates/or_cli/tests/mcp.rs` tool-shape tests; `scripts/check-repo.sh` secret scan | integration + gate |
| Prompt context | `apps/or_app/test/assistant_context_test.dart` (5) | widget |

Recorded test gaps: no automated test drives a real ACP harness end to end (the
journey is manual on macOS); no Linux or Windows assistant run is recorded; the
permission opt-in has no negative test proving a blocked tool call.

## Non-goals and rejected alternatives

- No session list, resume or transcript replay; a new app session starts fresh.
- No image or audio prompt attachments.
- No review-before-apply diff; permissions and undo are the safety net, and there
  is no grouped "revert this turn".
- Provider credential setup stays in the harness, not in OR.
- OR does not proxy or host a model, and does not ship a second agent hierarchy.
- A project-folder or chosen-folder workspace falls back to the MCP tools because
  it has no `project.json` pointer; that is a documented limit, not a defect.

## Open decisions

- **Real-harness end-to-end automation.** Every assistant test drives a fake or a
  recorded transport; no automated test starts a real `dsh` process, because a
  real harness needs credentials the test lane does not hold. A hermetic fake ACP
  server that replays a recorded session would answer it.
- **Permission opt-in proof.** R12 requires an explicit opt-in; no test proves a
  tool call is blocked while the opt-in is off. A fake harness that requests
  permission and asserts the refusal would answer it.
- **Linux and Windows assistant runs.** The panel and harness detection are
  exercised on macOS only; the other hosts are UNVERIFIED.
- **Grouped revert.** Whether a turn should be revertable as one unit is a product
  decision. It is deliberately not implemented, and undo remains per command.

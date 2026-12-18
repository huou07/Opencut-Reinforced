# Usability and capability pass — 2026-12-18

Scope: local pass on the Debian build `0.1.32+8a8e1fc15fb9` covering project
tabs/groups, web multi-project routing, Save As, layer-order compositing,
Assistant workspace/CLI routing, and desktop/web/portrait verification. All
changes are local; nothing was pushed or released on GitHub.

## Root causes fixed

### Project tabs, groups and session restore

- Opening a path already held by a background tab created a second session and
  left the tab with the old handle. `_openProjectPath` now activates the existing
  tab before recovery/open.
- Non-contiguous group membership produced duplicate headings with duplicate
  widget keys. `assignGroup` joins the group's existing run, `stripEntries`
  emits one heading per group (and keeps empty-group headings manageable), and
  group names/groups enforce the same 48-byte/32-group bounds as Rust.
- Launch restore applied remembered zoom/scroll/selection/playhead only to the
  final active tab and invented `host://open` for path-less host projects.
  Restore now seeds every tab's remembered view/playhead/selection, opens
  `host://open` by attaching with an empty host path, and falls back to the
  first restored tab when the remembered active tab moved.
- Quitting protected only the active tab. Exit now checks every open tab,
  asks/saves/discards through one choice, refuses while any export is active,
  and closes every session.
- Merely switching tabs re-recorded Recent Projects and bumped `lastOpened`.
  Removed; rename/save now call `_rememberSession` so tab names persist.
- Web persistence stored only group labels. localStorage now stores tab order,
  per-tab playhead/selection/zoom/scroll and groups; background playheads are
  no longer fetched through the active-project preview route.

### Web multi-project routing and Save As

- `RemoteProjectGateway` keyed identities by `ProjectId`; copies of a project
  can share that id, so two tabs routed to the first host entry. Identities and
  `RemoteProjectSession.id` now use the host's unique `ProjectInstanceId`, and
  the host application/activate/close routes prefer the run identity when a
  request names one. Revision updates are written back into the identity map
  after queries, commands, saves and checkpoints.
- Background export status/cancel/start send the session's own identity instead
  of the active tab's; activation is applied for save/checkpoint. Tab switching
  subscribes the host event stream only after the host pointer has moved.
- Web Save As used `window.prompt` and left the old tab open. It now uses the
  Flutter `HostProjectPathDialog` and closes the old host entry before opening
  the copied project, so the copy's project-id routing is unambiguous.

### Compositing layer order and text track effects

- `preview.rs` laid out video/caption/text layers in separate lists and always
  appended text above every video track; adjustments never graded text tracks
  and text clips dropped track effects/adjustment.
- Every visual clip now carries `layer_order` assigned across visual tracks in
  authored order; video, text, caption and adjustment layers are sorted into one
  stack. Text clips carry `track_effects`/`track_bypassed`/`adjustment`, apply
  track effects after the clip grade, and text adjustment clips become real
  `AdjustmentLayer` boundaries.
- Regression test: `text_layers_carry_their_track_order_and_track_effects`.
- Real export check: two CLI-created 320×180 30 fps projects with the Demo video
  and red text. Text below opaque video → frame 1 has 0 red pixels; text above
  video → frame 1 has 559 red pixels. Projects and frames are in
  `/home/huou07/or-demo/showcase-2026-12-18/renders/`.

### Assistant and agent workspace

- Native workspace changes only opened a new session with the old `_lastCwd` and
  overlay; changing harness/or-CLI settings did not restart. Native now restarts
  the client for workspace/harness changes and applies reasoning changes live;
  Reconnect is enabled when ready. Web workspace/harness changes restart the
  host harness through `/api/assistant/workspace`.
- `RemoteAssistantClient.dispose` posted `/api/assistant/disconnect`, killing a
  host session other tabs shared. Disposal now detaches; page `close-session`
  respects its `session_id`; permission answers validate the owning session;
  deleting a session clears its pending permissions; history replay restores
  permission requests and can answer them through the client.
- The host now writes `or-cli.json` and executable `tools/or` into the installed
  agent workspace, aligns the web persona with AGENTS.md routing, fixes the scale
  example to `1200` (milli-canvas), and exposes shader/audio-automation flags in
  CLI usage. Workspace guides were refreshed (removed nonexistent script
  references, corrected app-only lists, schema v7/path/easings, audio curves,
  shader flags, workspace-mode behavior) and the checked-in bundle rebuilt.
- Dead Web capability buttons (LUT add/remove, shader editor, transition preset
  save, saved-look save, searchable effect browser) are now explicitly labelled
  desktop-only instead of doing nothing. `orCli`/custom harness fields are
  disabled on Web with host-side hints.

### Web/portrait UX

- Removed web-reachable `Platform.pathSeparator` crashes in workspace path
  joining, materialised-scene naming and delivery-receipt naming.
- Portrait layout retains the left touch rail, compact top-bar project sheet,
  working tab groups, Assistant workspace picker and 44–48 px targets; live
  390×844 run produced no page errors.

## Verification performed

- `flutter analyze` clean.
- `flutter test` targeted suites: project tabs/groups/strip/sheet, session
  restore, remote close/gateway/export status, assistant controller/panel/
  settings/workspace, and the new background-reopen widget test all pass.
- `cargo test -p or_cli`: 200 pass; `or_app_bridge --lib`: 367 pass, 16 ignored;
  `or_web`: 81 pass; agent workspace `node --test`: 14 pass, 1 skipped macOS.
- `cargo check -p or_web` clean; repository package lane `deb` PASS at
  `8a8e1fc1` (local report `local-release-lane-8.json`).
- Live host checks: workspace runtime files exist and `tools/or project summary
  --attach project.json --json` returned the live Project Revision; Assistant
  Reconnect changed PID and session id while running; Project folder ↔ Agent
  workspace both returned running; Save As via web dialog produced the copy tab
  and closed the old host tab; second copy tab routed to its own instance id.
- Showcase: `/home/huou07/or-demo/showcase-2026-12-18/` with five real clips,
  contact sheets, screenshots and exported layer-order projects/frames. See its
  README for the clip-to-workflow mapping and hashes.

## Remaining limitations

- No flip/mirror transform, luma/alpha key or AI background removal.
- MotionScene/Curve/3D remain separate editing surfaces that materialise to
  ordinary video clips; there is no live typed timeline clip for them.
- Web effect-library browsing, LUT/shader library editing, saved looks,
  transition presets and desktop companion tools remain desktop-only (now
  explicitly labelled).
- Native Save As still shares the project id in the copied file; the web surface
  avoids the identity collision via run ids and closing the old entry.
- Web speech-model download and cloud TTS remain unsupported.

## Follow-up: Showcase was silent on the Web page

Showcase's video track V1 carries `solo: true` (it was soloed to isolate the
picture). The mixer counted any sound-carrying track's solo as an audio solo,
so V1's visual solo silenced every audio track: `GET /api/preview/audio` returned
a 192,044-byte WAV with peak 0 and RMS 0.0 (Demo was unaffected because its V1
was not soloed). This contradicted audio-mixer R8j: a visual solo must not
silence audio tracks.

- `preview.rs::lay_out` now counts only `TrackKind::Audio` tracks as audio solos;
  a visual solo isolates picture only, while an audio solo still silences video
  soundtracks.
- Timeline header semantic/active labels choose the solo group matching the
  track kind, so audio rows are not marked "silenced by solo" under a video solo.
- Regression test: `a_video_solo_leaves_audio_tracks_in_the_mix`.
- Live verification on `f1f0134c5329`: after relaunching Showcase, 1-second WAV
  windows at 0/10/30/60 s had peak 18,028/19,692/15,971/17,805 and RMS
  3,245–4,529; the browser Play click fetched `/api/preview/audio` (status 206,
  1,920,044 bytes) with peak 25,411 and no page errors.
- Release: `dist/opencut-reinforced_20261218-local-amd64.deb`, SHA-256
  `0f53547a00413d07a197aa1f0cca1c7673201c9c29d1845c6a0917422e1ae1b0`,
  installed as `0.1.32+f1f0134c5329`.

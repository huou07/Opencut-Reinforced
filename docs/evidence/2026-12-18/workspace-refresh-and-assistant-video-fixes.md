# Workspace refresh and Assistant video-workflow fixes

Last reviewed: 2026-12-18

Scope: why the 2026-12-18 usability-capability changes did not reach the
installed agent workspace, the stale Assistant CLI path, and the blockers found
when the built-in Assistant was asked to build a long video. This records what
was observed, what changed, and what remains open.

## Root causes

### Workspace guides stayed on the previous bundle

`c12437ca` refreshed `tooling/or-agent-workspace/docs/*`, `tools/README.md` and
the checked-in `bundle.json`, but left `BUNDLE_VERSION = 21` in
`tooling/or-agent-workspace/build.mjs`. `AgentWorkspace.install` refreshes
framework files only when the installed version differs from the bundle version,
so the installed workspace kept its 2026-12-16 files. Measured before the fix:
`~/.local/share/io.github.huou07.or_app/agent-workspace/docs/timeline-editing.md`
was 10,570 bytes with no `--gain-curve`, while the app's bundled asset was 12,844
bytes with three occurrences. The Assistant therefore did not see the new audio
curve, shader and transition flags and spent time reading another checkout
(`/home/huou07/gate-d36`) for parameter units.

The app build itself was not stale: `libapp.so` was built at 19:59:09 and
`libor_app_bridge.so` at 19:59:53 after `f1f0134c` (19:58:18), their hashes match
the release bundle, the package version is `0.1.32+f1f0134c5329`, and
`~/or-build/local-release-lane-9.json` names source `f1f0134c5329…` with artifact
SHA-256 `0f53547a…`. The 10:57 `or_app` file is the unchanged 24 KB Flutter
runner, not the app code.

### Stale `orCliPath` hid the real error

Assistant settings saved `/home/huou07/Projects/OR/target/debug/or` (built 18:34,
before `f1f0134c`, without `libavutil.so.60`). `resolveOrCliPath` accepted any
existing executable path before the bundled CLI, so the `or` MCP server could not
start and ACP reported only `-32603 Internal error`. The panel showed
“Assistant unavailable — Internal error”; Settings still said the harness was
found. Switching the saved path to `/opt/opencut-reinforced/or` connected at once.

### Shared workspace pointer and crash recovery

While the desktop Assistant worked on a new project, a served-web Assistant
started for the Demo tab and rewrote the shared `agent-workspace/project.json`.
The desktop session pointer still named the new project, so MCP tools and
`tools/or --attach project.json` disagreed about which project was open. During
a CLI audio batch the app process disappeared at 22:36:50; the turn ended
`aborted/disposed`, the 33-clip background render job was killed at 18/33, and the
periodic 30 s recovery checkpoint (22:36:41, revision 11) was older than the music
clip inserted at revision 12. On relaunch `_restoreSession` skipped the project
because a recovery checkpoint made `openProject` fail, and the restored tab row
contained only Demo.

## Changes

- **Workspace bundle**: `build.mjs` now hashes the sorted files into a SHA-256
  `fingerprint` and bumps `BUNDLE_VERSION` to 22; `AgentWorkspaceBundle` parses
  it and `.or-workspace.json` records it; `AgentWorkspace.install` refreshes when
  version or fingerprint changes. Workspace guides were updated for the new
  pointer ownership, the video-production guardrails (ask for missing assets, use
  real OR project data, never simulate OR UI/editor features in an external
  renderer, do not claim visual approval when the model cannot read images), and
  the bundle test asserts those rules and their fingerprint.
- **CLI selection and errors**: `resolveOrCliPath` probes a saved path and
  `OR_CLI_PATH` with `or version --json`, prefers the packaged sibling CLI when
  the probe fails, and the controller preflights the chosen CLI with the real
  stderr; ACP errors carry `data.details` and the stderr tail. Settings tests
  cover a stale debug path falling back to the bundled CLI.
- **Pointer isolation**: the served-web host writes `project.web.json` and its
  persona/docs point `tools/or` at that pointer; desktop keeps owning
  `project.json`. A Rust test proves a web pointer write leaves `project.json`
  untouched and removes only the web marker when no target is open.
- **Crash diagnostics**: Flutter records uncaught, binding and platform errors to
  `opencut-reinforced-errors.log` in the temp folder; the first bridge startup
  call installs a Rust panic hook that appends panic plus backtrace to the same
  log.
- **Recovery and restore**: a debounced checkpoint runs ~350 ms after the shell
  sees a dirty revision (including an external CLI `project_changed` event), an
  in-flight request coalesces so the newest revision is written, and exit flushes
  the checkpoint. `_restoreSession` now runs the interactive recovery
  inspection/choice/dialog before opening a restored tab, keeps the remembered
  row until the restore completes, and sets `_sessionRestored` only after all
  tabs and the active view are handled. Tests cover coalesced checkpoints and a
  remembered tab with a candidate recovery checkpoint.
- **Assistant panel and CLI contract**: the session/workspace/model rows share one
  compact row so the transcript has usable room at 1280x720, a background-job
  tool result is labelled “Background” instead of green “Done”, and
  `parse_cli_rational` accepts decimal seconds as the persona promises; page
  `--limit` values over the core cap return a message naming the allowed range.
  CLI tests cover rational/decimal times; panel tests cover the compact layout
  and background status; tooling tests cover bundle/fingerprint/guardrails.

## Verification

- `flutter analyze`: no issues.
- `flutter test` on `agent_workspace_test.dart`, `assistant_settings_test.dart`,
  `assistant_workspace_test.dart`, `assistant_panel_test.dart`,
  `assistant_panel_scale_test.dart`, `autosave_controller_test.dart`,
  `session_restore_test.dart`, `project_recovery_test.dart`, and the new
  recovery-restore widget lane: pass.
- `cargo test -p or_web pointer_tests`: pass.
- `cargo test -p or_cli cli_time_argument_tests`: pass.
- `cargo test -p or_app_bridge --lib a_video_solo_leaves_audio_tracks_in_the_mix`:
  pass (the `f1f0134c` fix is preserved).
- `node --test tooling/or-agent-workspace/test/*.mjs`: 16 pass, 1 skipped
  (macOS-only voice test).
- `bash scripts/check-repo.sh`: repository hygiene checks passed.
- Release package: `linux` lane `deb` PASS at source
  `430615b7bd4bb83137e1d757701b0f0c4bc85cee` in 159.84 s; artifact
  `opencut-reinforced-linux-x64-release.deb` SHA-256
  `f175f9d7dd9679c7f5aeb3d8b8e562dce5f122ad473df1c65704897f5d663109`,
  40,511,296 bytes; copied to
  `dist/opencut-reinforced_20261219-local-amd64.deb` and installed as
  `0.1.32+430615b7bd4b`. Installed `libapp.so` (00:58:21),
  `libor_app_bridge.so` (00:59:07) and `or` (00:59:57) match the new build.
- Live on the installed build: the app launched on `DISPLAY=:99`, restored both
  remembered tabs (Demo and Cinematic Showcase Eval, active Cinematic), and the
  installed workspace became `version: 22` with fingerprint
  `462c66456a2d09d12f73fb55977ea2ace9707a029ee86ad6f301b327ef21145f`; its
  `docs/timeline-editing.md` grew to 12,844 bytes with the `--gain-curve` flags.
  `or-cli.json` and `tools/or` point at `/opt/opencut-reinforced/or`; opening the
  Assistant started `dsh` plus `/opt/opencut-reinforced/or mcp`, showed the
  compact session/workspace/model row, and a read-only example prompt
  ("What is on the timeline right now?") ran
  `tools/or project summary --attach project.json --json` against the Cinematic
  project (revision 11, six empty tracks) and answered correctly in the panel.
- Crash replay on a scratch copy (`/tmp/.../crashtest/crash.orproj`) through the
  installed CLI: five SFX media adds, music clip insertion (revision 17),
  duplicate-time pan curve refused with `--pan-curve cannot have two points at
  the same time`, six SFX insert/gain pairs (revisions 18–27) completed without a
  panic; the 0.075 s tick clip was correctly refused as longer than its 0.074989 s
  source. No app-bridge crash reproduced headlessly; the exact 22:36:50 process
  exit therefore remains unattributed, now covered by the new error log and
  panic hook.

## Remaining open items

- The app process exit at 22:36:50 has no coredump or OOM record and did not
  reproduce in the headless CLI replay; the new error log/panic hook is in place
  for the next occurrence.
- Missing capabilities (AI background removal/matting, live typed 3D/curve
  timeline clips, multimodal image reading, prompt attachments) remain out of
  scope; the Assistant now reports them instead of simulating them.
- DSH background jobs still end with the app/session; resume is not implemented.

# The five editing workflows are usable from the UI

Date: 2026-12-17. Host: the Debian development host (Linux x86_64, Chromium under
Xvfb `:99`). Code: the working tree on `407a9e3c` (uncommitted local increment).
This receipt records fixing and exercising Web audio playback, the real AI
harness over Web, the Three.js/3D scene workflow, keyframe curves and speed
ramps, and multi-project tabs, plus the verification on the desktop build.

## What changed

- **Web preview audio.** `crates/or_web/src/server.rs` adds
  `GET /api/preview/audio`, a 48 kHz stereo 16-bit WAV window mixed by the host's
  `PreviewRuntime::render_audio_window` (same clip DSP, buses and master stage as
  playback/export) with `Accept-Ranges` byte-range replies. `POST
  /api/preview/transport` accepts `host_audio: false`, and `HostFrameRelay`
  implements `play_muted` through `PreviewRuntime::play_without_audio`.
  `apps/or_app/lib/screens/preview_audio_sink*.dart` plays the window in the
  browser, anchors the media element to the host playhead when decode starts, and
  re-anchors only after >1 s drift with a 2 s cooldown. Desktop uses the no-op
  sink.
- **Web AI Assistant.** `crates/or_web/src/assistant.rs` translates a copied
  `acp-command-code` provider to the `commandcode` provider registered by the
  `acp` profile, searches the desktop install roots plus nvm/pnpm roots, adds
  `Command Code (ACP)` (`cmd acp`), passes `LD_LIBRARY_PATH` / FFmpeg prefixes to
  the `or mcp` entry, and keeps `DSH_HOME`. The page reads
  `/api/assistant/status` for detection, sends the chosen harness kind on connect
  and restores harness status after connecting. The desktop overlay selection
  uses the same provider translation and profile priority, and the desktop MCP
  entry carries the same library path variables.
- **3D Three.js workflow.** The editor rail gained a **3D** tool
  (`three_d_panel.dart`, `three_d_scene_service*`, `three_d_model.dart`). It
  generates a glTF 2.0 scene in-app (cube/sphere/torus, colour, turntable or
  spin/pulse/wave animation) or takes an existing `.gltf`/`.glb` path. The Web
  surface writes the scene beside the project and starts the `gltf` companion
  through `POST /api/3d/render`; `GET /api/3d/status` reports the run. When the
  job finishes, the window imports the `.webm` through the ordinary media path
  and inserts it at the end of the first unlocked video track. The desktop uses
  the native bridge path. `scripts/gltf-render/render.js` now parses `.glb`
  bytes, honours the requested canvas size, fits the camera to the model box and
  plays glTF animation clips when present. Companion outputs started in Settings
  → External tools now auto-import the same way.
- **Curves, keyframes and speed ramps.** `keyframe_graph.dart` draws a draggable
  time/value graph per animated channel below its chips, sampled with the engine
  easing functions, with add/drag/select, easing chips and Remove point;
  `clip_animation_panel.dart` mounts it after the chips. `speed_ramp.dart` and
  `speed_ramp_dialog.dart` implement a stepped four-piece speed ramp from the
  inspector beside Playback speed (split, staged moves via `timeline.clip.move`,
  rate updates, repack).
- **Multi-project tabs.** `WebProjectWorkspace` now holds several live project
  entries with an active pointer, `POST /api/projects/activate` switches it, every
  application envelope is routed by its `project_id`, `/api/session` reports
  `tabs`, `/api/close` accepts a `project_id`, and the page's `HostSessionStore`
  restores the tab list. `RemoteProjectGateway` keeps per-tab identities; the
  desktop shell activates a neighbour when the active tab closes, persists closed
  tabs, propagates `dirty`, and New Project adds a tab. The tab title is an
  actionable semantics button on Web.

## Workflow runs

| Workflow | Surface | Result | Evidence |
|---|---|---|---|
| Web audio | Browser (Web) | PASS | `GET /api/preview/audio` 0–2 s returned 384,044 bytes, `pcm_s16le`, 48 kHz stereo, 2.000 s, mean −18.8 dB, max −4.2 dB. In Chromium, Play sent `{"action":"play","host_audio":false}`, fetched `/api/preview/audio`, and the `HTMLAudioElement` reached `paused:false`, `readyState:4`, `duration:10`, no error; `currentTime` tracked the host position (1.48 s → 1.20 s, 3.56 s → 3.29 s, 5.66 s → 5.35 s). Range request `bytes=0-99` answered 206 with `Content-Range: bytes 0-99/192044`. |
| AI Assistant | Web | PASS | Host status found `dsh`, `cmd`, `codex-acp`, `opencode`; connect selected `dsh` with provider `commandcode` and model `deepseek/deepseek-v4.1-flash`; a prompt returned `OK` (event sequence 1) and usage. |
| AI Assistant | Desktop | PARTIAL | Assistant connected and showed the model; the panel accepted and displayed a typed prompt, but no reply had arrived after ~90 s. Connection is verified; the reply is UNVERIFIED. |
| 3D scene → timeline | Web | PASS | The 3D panel sent a generated glTF to `/api/3d/render`; the host rendered 90 frames to `gltf-1797480544663.webm` (111,084 bytes, 1280×720, VP9, 3.0 s, 90 frames) in 7 s, imported it and added a 3 s clip at 74 s on V1 (clips 9→10, revision 169→171). |
| 3D scene → timeline | Desktop | PASS | Clicking 3D → Render in the desktop window rendered `gltf-1797483672569.webm` (111,084 bytes) and added it to V1 (9→10 clips, duration 74→77 s, dirty). |
| 3D renderer fixture | Host | PASS | `node render.js or-cube.gltf ... 6 1280 720` wrote six 1280×720 PNG frames with changing content; the job output above is VP9 1280×720 3.000 s / 90 frames. |
| Curve editor | Web | PASS | In a fresh `Progress Test` project with a 5 s clip, the inspector added an opacity keyframe; dragging the graph added a point at 0.625 s / 85.0% (saved as `5/8 · 8500`) and a later tap added 1.25 s / 85.0%; the keyframe chip's easing dialog changed the 0.625 s key to `ease_in` in the project state (revision 22→23). |
| Speed ramp | Web | PASS | Applying the default 1×→2× ramp from the inspector split the clip into four pieces (revisions 6→9), staged and repacked them with moves, and set rates `1/1`, `5/4`, `7/4`, `2/1` (revision 23); final clips are contiguous at starts 0, 5/4, 9/4, 71143/24000 with durations 5/4, 1, 5/7, 5/8 (total 3.589 s). |
| Preview/export of the edited project | Web + host | PASS | The Web export sheet (Ctrl+E → Continue) wrote `/home/huou07/or-demo/Progress Test.mp4` (1920×1080, H.264/AAC, 108 frames, 3.605 s); a CLI host export at 1280×720 was 108 frames, 3.605 s. The file was removed after the run. |
| Multi-project tabs | Web | PASS | Host API created/opened a second project, listed two tabs, routed a rename by `project_id`, activated and closed by id. In the page the tab strip showed both tabs; switching Progress Test ↔ Showcase changed the host active project, Ctrl+Z/Ctrl+Shift+Z moved Progress Test 23→24→25 while Showcase stayed at 171, and the 3D test had Showcase at 171 independently. |
| Multi-project desktop close/persist/dirty | Desktop code | PARTIAL | The tab model and existing shell/widget lanes pass (1,551 Flutter tests), and the active-tab close/persist/dirty edits are wired; a dedicated desktop pointer run of closing the active tab was not performed in this increment. |

## Tests and gates

- `flutter test --reporter compact` on the working tree: 1,551 passed, 6 skipped,
  0 failed (log `/tmp/alltests2.log`).
- New lanes: `test/three_d_model_test.dart` (3 tests) and
  `test/keyframe_graph_test.dart` (2 tests).
- `cargo test -p or_web --quiet`: 17 unit + 64 server tests passed.
  `cargo test -p or_app_bridge --test web_surface --quiet`: 9 tests passed.
  `cargo fmt -p or_web -p or_app_bridge --check` passed.
- Flutter `analyze lib` passed with no issues.
- The final rebuilt Linux bundle and staged Web build share `main.dart.js`
  SHA-256 `2fff9fe63a68ae0fd1d9f37cbf88a64645295f09e610717f0809643a820d22cd`;
  the host is PID 2751914 on the Debian host serving OpenCut Reinforced Showcase
  at revision 169 clean (test projects and generated files were removed).

## Limits

- Desktop Assistant first reply is unverified (connection and model are shown).
- The speed ramp is a stepped four-piece ramp of ordinary clips, not a stored
  continuous time-remap curve; it changes the clip into four clips and undo steps
  through those commands.
- The cross-track ripple for a ramp is limited to clips on the same track; other
  tracks are not moved.
- Web export's receipt/DOWNLOAD action was not re-exercised in this run; the
  host wrote and the probe validated the exported file.
- Cloud TTS/cloud voice was not tested by instruction; local speech paths were
  left as previously recorded.

# Corrective pass: project workflows, Assistant sessions, multi-tab/groups, 3D and curves

Host: Debian, running the release bundle
`apps/or_app/build/linux/x64/release/bundle/or_app`, embedded surface
`0.0.0.0:8737`; remote checks used `http://10.8.0.1:8737/` on `wg0`
(`ufw allow 8737/tcp on wg0` was already present; `ss` shows `0.0.0.0:8737`).
Working tree is local and uncommitted for review (restored earlier WIP plus
this pass).

## Root causes fixed

| Area | Cause | Fix |
|---|---|---|
| Create project on the web | Host suggested `$HOME/OR Projects/...` but never created the directory, and the picker used `window.prompt`; host `create_project` did not create parent folders | `create_project` creates parent directories (`WEB_PROJECT_FOLDER_UNWRITABLE` on failure); web create now uses two Flutter dialogs (name + prefilled host path from `/api/projects/suggested-path`) |
| Open project on the web/mobile | Only the desktop File menu or an empty `window.prompt` existed; Projects screen showed Open Project only with no active project | Added `/api/projects/recent` (open + host recent list), `HostRecentProjects` gateway, `HostProjectDialog`, and an Open Project header action on Projects |
| Remote mobile layout | 40 px desktop menu bar, 272 px timeline track header and a cramped top bar were drawn on a phone; tab strip was hidden with no replacement | In-window menu bar hidden below 760 px; narrow timeline header 136 px with a More-actions menu carrying lock/solo/mix/move/mute/effects/remove; OR brand hidden below 480 px to keep the project name readable; compact tab button + `ProjectTabsSheet` |
| Assistant sessions | Only one in-memory conversation existed; no list/switch/rename/delete; background updates were not session-routed; reload lost transcript | Host `AgentSession` records per ACP session (events/config/permissions/busy/name), `session/list`-equivalent CRUD (`/api/assistant/sessions`, `/select`, `/rename`, `/delete`), session-id routing in ACP updates, user+update event history replay for Web reload/select, controller conversation map, session selector + sessions sheet (desktop/web/mobile) |
| 3D object drag | Viewport mixed global `focalPoint` with `localFocalPoint`, so a drag moved the object several units off screen | Both use `localFocalPoint`; test asserts a 30 px drag stays < 1 world unit |
| Motion/Curve on the web | `MotionLibraryController` called `path_provider` and the Rust bridge directly; no web gateway existed; `canonicalSourcePath` called `File.resolveSymbolicLinksSync()` and only caught `FileSystemException` (`UnsupportedError` escaped), so timeline insertion of rendered clips failed | `/api/motion/call` web actions (library, new/edit/read/preview/materialize/scene operations; host base64 previews; parent folder creation), `RemoteMotionLibraryGateway` + web factory/root loader, starter `readStarter` path, `canonicalSourcePath` web-safe; Motion web curve editor now works and inserts |
| UI audit | Tool tabs truncated to `Me…/Mot…/Sco…/Leve…`; 3D described as unavailable on mobile sheet; web library error; dialogs overflowed; 3D/curve semantics missing; tabs restored by file stem | Icon-only rail below 560 px (labels stay in tooltips/semantics), 3D added to mobile tool-sheet set, dialog width constrained, semantics for curve graph/handles/preview time/tab rows, remembered tab names from host, tab group labels persisted in localStorage, projects header Open Project |

## Verified (real interactions)

- **Desktop web (host 0.0.0.0:8737)**: create project via new dialogs (rev
  `Tab QA One`), open `demo.orproj` via host recent dialog, 3 tabs, create
  group `Release set`, collapse/expand, switch tabs, save and close a tab;
  selection on Showcase survives switch to Demo and back; Assistant: create
  second session, rename to `Showcase planning`, real prompt answered `OK`,
  switch to Session 1 and back preserving transcript, reload restores history,
  delete active and delete last (auto-new session); 3D: orbit/move/render adds
  clip (revision 170→172); Curve: Title card starter → edit_scene/preview calls →
  materialize → insert (revision →175 dirty); Web project create/open/tabs/groups
  verified after directory fix.
- **Remote mobile (`http://10.8.0.1:8737/`, 390×844 touch)**: tabs sheet with
  group `Showcase set`, switch project, compact 136 px track header + track
  actions menu, Projects header Open Project dialog with host recent list, no
  overflow; Assistant sessions sheet; touch swipe dock → 3D viewport orbit.
- **Native Linux app (Xvfb)**: `scripts/or_ui.py --target linux
  run scripts/ui_scenarios/motion-starter.json` → `OR_UI=PASS` (create project
  → Title card → insert on timeline; report in
  `/home/huou07/or-demo/showcase-2026-12-17/native-ui/`). Desktop capture in
  `screens/desktop-native.png`; host project revision/dirty seen as 80.20 s,
  6 tracks, 125 clips, 2 extra clips from 3D+curve.

## Tests

- Flutter focused: 106 passed (`assistant_sessions`, `assistant_panel`,
  `assistant_panel_scale`, `project_tabs`, `project_tab_groups`,
  `project_tab_strip`, `project_tab_sheet`, `session_restore`,
  `three_d_model`, `motion_library` including curve editor), `flutter analyze`
  clean.
- Rust: `or_web` 17 passed, `or_motion curve` 9 passed (includes new
  `set_animation`/`set_camera` typed edit tests), `cargo check -p or_app_bridge`
  clean.

## Showcase

`/home/huou07/or-demo/showcase-2026-12-17/`:
`01-projects-tabs-groups.mp4` (40.2 s), `02-assistant-sessions.mp4` (48.5 s),
`03-3d-editing.mp4` (39.0 s), `04-curve-editing.mp4` (58.4 s),
`05-mobile-remote-wireguard.mp4` (42.6 s), master
`OpenCut-Reinforced-Showcase-2026-12-17.mp4` (228.7 s), plus contact sheets,
`screens/`, native-ui artifacts and the used `.orproj` fixtures. All clips are
recordings of the running app; cursor rings are a recording overlay only.
Old 2026-12-16 74 s showcase files are left in place for the old receipt but
are marked superseded in the folder README.

## Limits (with evidence)

1. **Physical phone not driven**: the remote clip and checks use Chromium
   mobile touch emulation against `10.8.0.1:8737` on `wg0`; a WireGuard peer
   `10.8.0.2` existed with a recent handshake, but no physical-device UI
   interaction was performed.
2. **Assistant sessions do not survive host process restart**: ACP advertises
   `sessionCapabilities {close, list, resume}`, but DSH's `session/list` items
   carry only `sessionId`/`cwd` (no title/timestamp) and a probe resume of an
   old session outside the host overlay failed with
   `no adapter registered for provider "commandcode"`. Sessions live for the
   host process; Web reload restores them from host event history. ACP
   session/delete is not advertised (only close), so delete closes the live
   session and removes it from OR's list, not the harness's historical store.
3. **Motion web library media**: starter/scene text and curve previews work via
   host base64 PNGs; library asset thumbnails that point at host files are
   placeholders in the browser, and frame-sequence import (needs folder listing)
   prints an explanatory message on web instead of pretending to work.
4. **3D viewport scope**: built-scene viewport uses the same generated mesh,
   transform and camera parameters that are written into glTF; arbitrary
   `.gltf/.glb` model files show a placeholder in the viewport and are rendered
   only through the host Three.js companion.
5. Still `window.prompt`-based on Web: Save As destination and some host media
   path pickers (captions/timeline/relink/companion input). Project create/open,
   the flows in this pass, use Flutter dialogs.

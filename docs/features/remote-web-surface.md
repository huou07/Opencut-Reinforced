# Remote Web Surface

Last reviewed: 2026-12-30

Scope: how the host serves the same editor to a browser, which projects and host
tools the page can use, and what it deliberately does not do. The trust question is
settled in
[security-boundaries.md](../architecture/security-boundaries.md); the decision is
[ADR 0027](../adr/0027-a-remote-browser-is-a-second-view-not-a-second-editor.md).
Platform support in this branch is Linux only.

## What it is

A browser can create, open, save, save as, close and switch projects hosted on
the host machine, see the current timeline and viewer, and make the same edits the
window makes — because the page is a client of the same Rust core and the same live
`SharedProjectHost`, not a copy of the editor. A project opened in one surface and
the other share one host handle by canonical path; different projects stay separate
host sessions. "Remote" here means another client of the host, not a second editor
implementation.

**On by default.** The server starts at launch when the stored preference asks for
it, even at the host's Home screen before a project is selected, and Settings →
General → Remote (web) is where the port is chosen, the address is shown and the
switch turns it off. The choice is stored in `editor-settings.json`
(`remote_web_auto_start`, `remote_web_port`) rather than held in memory, so
restarting the app does not silently close the port — which is what it did until
2026-12-09, when a packaged local release opened with nothing serving and no row
saying why (`docs/evidence/2026-12-08/a-browser-is-a-second-view-of-one-project.md`,
"On by default"). The server stays up while the active project changes or closes; it
stops with the host window or the switch. A host that cannot serve refuses at start
and says so in the row, and a project still opens when the port is taken.

## Using it

1. Open a project in OR on the host, or create or open one from the page's Home
   screen (the server may already be running with no project open).
2. Settings → General → Remote (web) → **Serve to this machine and VPN**.
3. Open the address the row shows (`http://127.0.0.1:8737/` on this machine, plus
   any named VPN interface address the host advertises) in a browser.

The server binds only loopback (`127.0.0.1`, `::1`) and addresses of **named
VPN interfaces on this host** (`wg*`, `tun*`, `tailscale*`, `zt*`, `ipsec*` on
Linux; explicitly named VLAN/VPN adapters on Windows; never macOS's system
`utun*` tunnels). Wildcards (`0.0.0.0`, `::`) and LAN addresses are refused,
including one typed into `OR_WEB_BIND` (`OR_WEB_BIND=auto` or an unset variable
means loopback plus named VPN interfaces). The Settings row names only those
addresses; **Copy address** puts one on the clipboard.

The server stays up while the active project changes or closes; it stops with the
host window or the switch. Turning the switch off releases the port immediately.

## 2026-12-30: Assistant composer submit reset; export fps on the page

- Sending a prompt (Send button or the soft keyboard's Enter/Done) on Mobile
  Web left the layout lifted: clearing the composer mid-composition raced
  Android Chrome + the Flutter web engine's cached viewport geometry, the
  soft keyboard closed, and neither a `visualViewport` resize nor the page
  offset was reconciled (it only recovered after opening and closing the
  keyboard again). `index.html` now tracks the keyboard open -> closed
  transition (`keyboardIsOpen`, `keyboardWasOpen`) and always dispatches a
  synthetic viewport resize when it ends, and exposes
  `window.__orReconcileKeyboard`; Dart's `reconcileWebKeyboardGeometry()`
  (called after submit, on the next frame and after the keyboard hide
  settles) plus `FocusNode.unfocus()` on web closes the IME connection
  deterministically and re-measures the viewport.
- The sent prompt could reappear in the empty composer a frame later: the
  Gboard/Vietnamese IME wrote the committed sentence back through
  `TextInputClient.updateEditingValue`. The composer uses
  `ComposerTextEditingController`: `clearSubmitted` empties the value
  (composing included) and arms a short echo guard that swallows the sent text
  or a re-composed prefix of it, re-asserting the empty editing state to the
  DOM; new text typed by the person ends the guard, and `restoreRefused` puts
  the text back when `AssistantController.send` returns `false` (refused
  before dispatch). Test: `apps/or_app/test/composer_text_controller_test.dart`,
  `apps/or_app/test/assistant_controls_test.dart`,
  `apps/or_app/test/viewport_recovery_test.dart`.
- The export progress badge and the Export Status Queue row show the measured
  throughput (`42.5 fps`) when a rate exists — from the same
  `ProjectExportJob.progressFps` / `ProjectExportQueueItem.fpsNow` the desktop
  reads (`progress.fps` on `/api/export/status`, `fps_now` in the queue
  snapshot).

## 2026-12-29: desktop close clears the borrowed web session; caches capped

- Closing a project in the desktop while the page viewed it left the borrowed
  entry in the web workspace answering `503 WEB_SESSION_CLOSING` (its shared host
  was closing) until a restart. `sync_from_canonical` now drops a borrowed entry
  whose host is closing, so `/api/session` reports an empty session.
- `web-thumbs` keeps at most 512 files (oldest pruned on write); `audio-cleanup`
  keeps 64; stale `*.bak-*` copies in the app-support root older than 7 days are
  removed at startup. `media` above 2 MiB is no longer embedded in the `.orproj`
  bundle (schema 22) — it travels in the project's `media/` folder.
- **The page sees a missing media source.** Every `/api/query` media answer
  (`media.list`, `media.get`) and the `/api/media` and `/api/project/snapshot`
  rows now carry `source_available`, the same `MediaSourceRef::is_available` the
  window's rows read from the bridge. The remote gateway maps it to
  `ProjectMediaItem.sourceAvailable` (absent → `true`, the old default). A
  schema-22 copy whose `media/` folder was left behind now shows "Source file is
  missing — Relink Source…" per row and the "Relink N Missing…" batch on the
  page, instead of presenting the gone file as present and offering no repair.
  `relink-missing` relinks the >2 MiB project-owned rows back to the folder that
  moved (measured 2026-12-29: `Minh hoạ về AI` v22 copy without `media/` → 2
  missing, relinked 2, 0 left).
- **The snapshot clamps to the core page caps.** `/api/project/snapshot` clamped
  `media_limit`/`clip_limit`/`marker_limit` to 200 while the core caps every
  page at 100, so a caller asking for 150–200 got `INVALID_ARGUMENTS` on the
  clips/media pages; the clamp is now the core's own `MAX_*_PAGE_SIZE`.
- **One refresh is one read of the files.** `project.summary` (called by every
  `/api/session`, bridge `summary()` and the viewer's 16 ms preview tick
  through `ensure_program`) used to decode the canonical `.orproj` twice and the
  recovery sidecar once per call while holding the host lock: 35–40 ms per
  call on a 13 MB v21 project, so commands queued behind it for 200–1100 ms.
  The status snapshot is now cached by the canonical + sidecar file stamps and a
  miss reads the canonical once (`inspect_recovery_against`). A media page
  refresh also stops re-requesting a preview that is already ready (the queue
  was handed the whole page on every `project_changed`).

## 2026-12-28: workspace watch, deferred capability probe, headless startup

- The desktop window watches the support directory for atomic `tabs.json`
  replacements (`SessionStore.watch`, directory watch + `FileSystemMoveEvent.destination`)
  instead of reading the canonical row every 1.5 s; a 10 s safety timer remains
  as the fallback when the store cannot watch (in-memory stores in tests) and
  the watch re-arms if it errors or ends.
- Home does not probe encoders: `ensure_machine_profile` builds the hardware
  profile without the encoder open table and `ensure_machine_profile_with_encoders`
  plans the encoder lanes when the Performance report, Export dialog or Settings
  asks. `MachineProfile` probing restricts the Vulkan loader to hardware ICD
  manifests (`VK_DRIVER_FILES`), so `lvp`/`gfxstream` are not loaded on a host
  with a real GPU. `defaultEditorSettingsStore()` is one shared instance with a
  stat-stamp cache, so `editor-settings.json` is not re-read on every open.
- `--headless-web` skips `g_application_register` (which started the
  `org.freedesktop.portal.Desktop` proxy) and runs a plain `GtkWindow` with the
  session bus pointed at an unreachable socket, so a host with no session
  D-Bus reaches `/api/health` 200 in ~130 ms instead of 42–50 s.

## What the page does

- **Projects** — Home creates a project on the host, opens a host path, switches or
  closes projects, restores the host's project after a reload, and **Save As** copies
  the file to a host path and opens the copy. A browser-local recent list records
  paths and names and survives a reload; the host's active project is restored on the
  next page load.
- **Timeline** — media, video and audio tracks, clips drawn from the project's own
  models, ruler, playhead, selection. Clips are read page-by-page through
  `timeline.clips`, because the core caps a page at 100. A track head reads `V1`,
  `A1`, `T1` or `C1`, counted per kind exactly as the desktop timeline counts them
  (`apps/or_app/lib/support/timeline_labels.dart`), and a clip carries its media
  file's name.
- **Viewer** — a frame for the playhead, relayed from the desktop preview runtime,
  with a scrub bar and a timecode. Dragging the scrub bar seeks; the frame is
  re-asked once the drag settles rather than on every pixel.
- **Media library** — the project's media, served by `media.list`, with the same
  second line the desktop library draws: the format names, the duration, the
  picture size and codec, and the audio codec, as `mov, mp4 · 0.512 s · 32×24 h264 ·
  Audio aac`.
- **Import** — the media library's Import Media asks the page's own file dialog and
  uploads the bytes to the host, which writes them into `<project dir>/imports/`
  and runs the same probe and `media.add` the window runs. The result is an ordinary
  undoable command and appears in the window too. A host path can also be imported
  through `POST /api/media/import`. Folder import prompts for a host folder and imports
  each file through the same importer, on both the window and the page.
- **Media pictures** — a library row asks the host for its thumbnail or waveform
  (`POST /api/media/artifact`) and reads the bytes back under the key it is given
  (`GET /api/media/artifact?kind=…&key=…`). The cache, its FFmpeg and its files stay
  on the host; a build without a cache answers `WEB_ARTIFACT_UNSUPPORTED` and the
  row falls back to the still frame route.
- **Transition picker** — each join is drawn over the clip's own footage
  (`GET /api/preview/transition?track_id=…&clip_id=…&kind=…&progress_basis_points=…`),
  through the window's own renderer and decoder; the page cannot grow a second
  frame path, so the surface carries the PNG and the picker treats a refusal as
  "no picture for this join". A build without the door answers
  `WEB_TRANSITION_UNAVAILABLE` and the picker falls back.
- **Stabilisation and follow** — `trackTimelineClip` asks
  (`GET /api/preview/track?track_id=…&clip_id=…&stabilise=…&stride_frames=…`)
  and the host runs the same decode walk and the same timeline command the window
  runs, so the page's inspector shows the same keyframe count, measured frames and
  working factor, and the edit lands on the project revision the host owns. A
  refusal (no sequence rate, no picture, stale revision) answers its own code.
- **Inspector** — the selected clip's name, its track as `V1`/`A1`, start and
  duration, read from the timeline model the page already has. Its cards are the
  window's, including the animation card and its eight motion presets; on a
  browser window the card sits below the inspector's scroll, so a narrow screen
  reaches it by scrolling that column.
- **Editing verbs** — undo, redo, cut at the playhead and delete the selected clip,
  sent as the application's own `history.undo`, `history.redo`, `timeline.clip.split`
  and `timeline.clip.delete` commands. The chords are the desktop window's, and all of
  them are measured on the page: `Ctrl/⌘ Z` and `Ctrl/⌘ Shift Z` step the revision
  (21→22→23→24), `S` and `Ctrl/⌘ B` split a selected clip when the playhead is strictly
  inside it (26→27, 28; 29, 30), and a cut at the clip's own edge is a deliberate no-op
  because it would shorten nothing. The blade tool (`C`, then click a clip) cuts at the
  pointer. Delete is answered only while no field has focus, the rule
  `apps/or_app/lib/shell/app_shell.dart` states for its own editing verbs, and it asks
  first: the dialog reads "Delete clip?" with labelled **Cancel** and **Delete**
  buttons, and the confirmed delete is an ordinary `timeline.clip.delete` the undo
  chord reverses (measured 2026-12-14, revision 44 → 45 → 46;
  `docs/evidence/2026-12-14/delete-from-the-page-asks-first.md`).
- **Save** — writes the project where the host writes it; **Save As** copies it to a
  chosen host path through `/api/projects/save-as`. The project file never travels.
- **Export** — File → Export runs the host's exporter (`POST /api/export/start`) and
  writes where the host writes; the receipt offers **Download**, served back only for
  a destination this surface started (`GET /api/export/download`).
- **Interchange** — File → Export Timeline as OTIO… downloads the cut as OTIO JSON
  (`POST /api/otio/export`); File → Import Timeline from OTIO… prompts for a host
  path and adds its tracks and clips through the same importer
  (`POST /api/otio/import`). The conversion and media resolution stay on the host.
- **Captions** — import opens a host `.srt`/`.vtt` path, previews the cues in the
  review dialog and adds them through the ordinary caption command; export opens a
  host `.srt`/`.vtt` path through `/api/captions/preview` and `/api/captions/export`.
- **Media repair** — **Clean up Audio** and **Relink Source** run on the host through
  `/api/media/cleanup` and `/api/media/relink`. Relink credit uses
  `POST /api/catalogue/lookup` on the host rather than the desktop's file reader.
- **Host tools** — the Assistant panel uses the host's DSH/ACP process, overlay,
  workspace and MCP `or` tools; the page never starts a local process. **Generate
  voiceover…** lists the host's system voices and any installed local speech-engine
  voices (prefixed `Local · `), synthesizes host WAVs through espeak-ng or a running
  local engine, and imports the lines and captions. The **Local speech engine** panel
  in the same dialog lists the host's engine catalog, downloads and installs VieNeu on
  first use, starts and stops an engine-owned loopback process, streams the engine log,
  and starts a custom OpenAI-compatible server from its command. **Generate music…**
  renders the bed with the page's own `MusicService`, uploads the bytes through the
  host's media path and places the imported clip; the page never writes a project
  file. A reloaded page re-adopts the live host Assistant session, and Reconnect is
  disabled while the page is connected. The Local speech engine panel also accepts a
  browser-chosen reference clip and **Enrol voice**, after the rights acknowledgement,
  to add a cloned `Local · ` voice to the installed picker; the host receives the clip
  bytes and forwards them to its running loopback engine. The host also keeps the
  reference clip under its application-support voice store and re-enrols a clone the
  engine forgot when the voice list is read after a restart, so the picker offers it
  again without another upload; cloud voice providers remain desktop actions, while
  **Record voice…** records in the browser and the host writes the take
  through its media import path, listed under
  [Gaps](#gaps-on-the-page-2026-12-16). Installed local voices join the host picker when
  its engine is reachable; see
  [the local-voice receipt](../evidence/2026-12-16/the-local-voice-reaches-the-page.md),
  [the local-engine receipt](../evidence/2026-12-16/the-host-owns-the-local-engine.md),
  [the voice-enrolment receipt](../evidence/2026-12-16/the-page-enrols-a-voice.md) and
  [the recording receipt](../evidence/2026-12-16/the-page-records-a-take.md). The
  export sheet now also offers PNG sequence on the page: the host packs the finished
  folder as one ZIP archive for the page to download, see
  [the sequence receipt](../evidence/2026-12-17/the-page-downloads-a-sequence.md).
- **Live updates** — `GET /api/events` is a server-sent event stream carrying the
  host's own `ProjectChanged`/`ProjectSaved`/`SessionClosing` events, so an edit made
  at the window appears in the page without a reload, and a changed revision reloads
  the timeline.

## 2026-12-20: restored Flutter Web, shared workspace, host/client files and PWA

The served page is the **original Flutter Web application** in `apps/or_app`, built
with `flutter build web --release --no-web-resources-cdn` and staged into `data/web`
by `scripts/stage_web_bundle.sh`. The intermediate handwritten native client in
`crates/or_web/assets/` has been removed: there is one authoritative editor UI, the
same widget tree, navigation, panels, timeline, inspector, Viewer, Assistant,
MotionScene, curves, 3D, dialogs and responsive layouts the desktop window runs. The
server serves the staged build only and still owns every `/api/*` route, including
the shared workspace/project handles and the upload/browse/download handlers added
while the native client existed. The desktop window is visually and behaviorally
unchanged.

- **Shared workspace** — browser and desktop read/write one canonical workspace
  (`tabs.json`, recent-project ordering, shared live project handles). `/api/events`
  and `/api/workspace/events` announce `workspace_changed`; the page adopts the
  host's tabs without moving its active pointer until the remembered active tab is
  activated, and follows active-tab changes made in the desktop window. Project
  revisions stay the conflict guard (`REVISION_CONFLICT`); opening the same project
  copy is refused by name rather than replacing the tab.
- **Host storage vs this device** — a Web-only Flutter `Host & device` destination
  (using the existing OrPageLayout/OrPanel/dialog widgets) browses host projects,
  media and exports within the permitted roots, opens host projects, and downloads
  host media/exports with progress, cancel/retry and HTTP Range resume. Device files
  upload through chunked resumable `/api/uploads/start` → `PUT .../chunk?offset=…` →
  `.../finish` with progress, cancel, retry, size and SHA-256 verification before the
  host's normal project validator or media importer sees a final file. `.orproj`
  uploads open through the normal project path; duplicate/refused copies surface the
  host code and sentence.
- **PWA and low-data mode** — `apps/or_app/web/manifest.json`, `index.html`,
  `flutter_bootstrap.js`, `sw.js` and `offline.html` provide the OR favicon/icons,
  manifest, custom bootstrap (local CanvasKit) and a bounded application-shell
  service worker (`or-flutter-shell-*` cache, API/media never cached). The server
  adds Brotli with Gzip fallback (including `.wasm`), ETag/`If-None-Match` 304,
  `no-cache, must-revalidate` for shell files and immutable `?v=` caching. The
  Flutter Web client keeps a bounded IndexedDB cache (`or-web-cache-v1`, 256
  entries / 24 MiB normally, 64 / 8 MiB in low-data) for preview frames and
  WebP/AVIF thumbnails; low-data mode (Settings → Editor, persisted in
  `localStorage`) requests 640 px preview frames, WebP low-data thumbnails and skips
  audio prefetch. Offline reload serves the cached Flutter shell; reconnect reloads
  and restores the host workspace.
- **Branding** — every web/PWA, desktop, Android, macOS, Windows, Linux packaging,
  Windows `.ico` and Flatpak icon is generated from `assets/branding/OR-logo.png`
  (729×496 RGBA, SHA-256 `a2ee547d…8328`) by `scripts/generate_brand_icons.py`; the
  supplied `OR-logo.png` is byte-identical. The earlier placeholder circle and
  hand-drawn native assets are not used.
- **Verification** — see
  [the restoration receipt](../evidence/2026-12-20/restored-flutter-web.md) for the
  before/after Flutter Web screenshots at all required viewports, real Chromium
  preview/audio playback (including over WireGuard), host/device upload/download,
  cancellation/retry, PWA offline/reconnect, low-data/IndexedDB, desktop↔web
  workspace sync, transfer measurements, tests and honest limits.

The earlier dated sections below (2026-12-13…2026-12-19) record the Flutter Web
client's measurements and remain historical evidence for that implementation.

A sequence can be created from the page: the timeline's add menu offers
"Add sequence clip…", the **New sequence** dialog's input is a real `<input>`, and
**Create** makes the sequence the picker then lists ("Shot A · 0 clip(s)"), and
choosing that row places a compound clip at the playhead on the first unlocked video
track (measured on the applied project: clip `938a7c5f…`, content `sequence`, `5/1`
for `5/1`). Placing a compound clip does not select it, so the strip's **Sequence
contents** button is not there straight after the picker closes.

The drill-in then opens in a browser by any of three routes: the strip's **Sequence
contents** button, a **double tap on the clip body**, or the command palette's
**Open the Selected Sequence** (Control+K, type, Enter). All three call
`EditorShellPreviewScreen.openSelectedCompoundClip`'s handler and the same
`onReadSequenceTimeline`. Until 2026-12-14 the last two did not exist and the first
answered "That clip does not name a sequence": the page's clip parser dropped the
host's `content.sequence`, so the model had no sequence id to ask for
(`docs/evidence/2026-12-14/the-browser-asks-for-the-sequences-timeline.md`). With the
parser fixed, the live page issues `project.sequence.timeline` with
`{"sequence_id":"5df6e082…"}` after the palette route — the host interaction the
drill-in is made of. The compound clip's own row is in the page's accessibility tree: an ARIA snapshot
of the live page (2026-12-14, Demo at revision 46) lists it as a button named
"Sequence Duration: 5/1 Timeline start: 5/1 Timeline duration: 5/1 Sequence,
starts 5/1, duration 5/1, spans 5/1 to 10/1 Sequence" beside the media row's own
button. A screen reader and a script can both reach it by name. Two earlier dumps
said it was absent: one read only `aria-label` attributes and the other printed
the first matches it found (`docs/evidence/2026-12-14/the-compound-row-is-in-the-page-tree.md`).
The strip route is measured on the live page: a click on that button opens the
`Sequence contents` strip button, and the panel opens with `Back to the timeline`
and its add-track controls (`docs/evidence/2026-12-14/the-primary-tap-opens-the-drill-in-on-the-page.md`).

Once open, the contents panel is a real nested editor in the browser. The close
control now carries a semantics label (not only a tooltip, which a browser exposes
as a message on an unnamed node), so the open panel is findable by name. The panel's
body controls are exposed as a node's text rather than as `aria-label`: after a
drill-in the empty state offers `Add a video track` at `16,276` (139×32), and
pressing it sends the scoped verb to the host —
`POST /api/command` carrying
`{"sequence_id":"5df6e082…","command":{"command_id":"timeline.track.add",…}}` — which
moved the live project from revision 40 to 41 with `dirty: false`; the sequence then
reads one track and zero clips, and the empty-state offers disappear. **Undo from the
page** (`Control+Z` with the panel open) put it back: revision 42, the sequence reads
zero tracks again. Same receipt: `the-browser-asks-for-the-sequences-timeline.md`.

A probe looking only at `aria-label` misses those controls, and a script must read
`textContent` for this panel; the earlier "22 nodes, none of the controls" reading was
that mistake, not a missing control.

### The inspector's keyframes are reachable, and saving is explicit

The inspector scrolls on the page, and its animation section sits at the bottom of
that column: each channel (opacity, position x/y, scale, rotation, volume) draws an
`Add at <time>` button and its keyframe chips. Pressing one applied a keyframe to the
host (revision 41 → 42 on the sample) and `Control+S` wrote it to the project
(`docs/evidence/2026-12-14/a-keyframe-added-in-the-browser.md`). The page's edits are
not auto-saved the way a person might assume: the 30 s autosave is the recovery
checkpoint, so a browser edit stays dirty until **Save Project** is used.

### The clip menu opens from a secondary click on the page (2026-12-16)

The timeline's clip menu (split, ripple, reverse, hold this frame, delete,
advanced actions, and for a compound clip "Show sequence contents") is built by
`_showClipMenu` in `apps/or_app/lib/screens/editor_timeline_panel.dart`. A
trusted right click on the final bundle opens it: Playwright's right click on the
`01.mkv` clip lane at `(398, 841)` on the 1600×1100 page produced pointer-down
events carrying `kSecondaryMouseButton`, and the semantics tree then contained
`Split at playhead` (Ctrl+B), `Duplicate` (Ctrl+D), `Play backwards`, `Hold this
frame`, `Delete` (Del), `Ripple delete` (Shift+Del) and `Advanced clip actions…`
(log `/tmp/or-secondary-clean.log`). The earlier 2026-12-14 no-menu readings were
failures of that build/probe, not a browser limitation.

The menu also remains reachable with a primary tap from the selection strip's
**Clip actions** button (`tooltip: 'Clip actions'`, wrapped in
`Semantics(button: true, label: 'Clip actions')`), so both mouse conventions work.

The selection also moves without pointing: the palette's **Select Next Clip** and
**Select Previous Clip** walk the loaded clips in the timeline's order (start, then id)
through `selectAdjacentClip`, and the strip and inspector follow. Measured on the
live page: from nothing selected, one press selected the zero-start clip
(`tiny_h264_aac.mp4 · 00:00.000 – 00:00.500`), the next selected
`long720_h264_aac.mp4 · 00:00.000 – 00:05.000` with its TRANSFORM section
(`docs/evidence/2026-12-14/the-keyboard-walks-the-clips.md`).

A plain (primary) click on the same lane does select: the inspector then lists the
clip's own controls — "Playback speed", "Play backwards", "Hold this frame" — at
`1608,148`, so most clip actions are reachable from a browser through the inspector.

## 2026-12-17: audio, real assistant, 3D, curves and multi-project tabs

**Preview audio reaches the browser.** `GET /api/preview/audio?start_numerator=…&start_denominator=…&duration_numerator=…&duration_denominator=…`
mixes the programme through the same runtime, clip DSP, buses and master stage
as preview/export and answers a 48 kHz stereo 16-bit WAV window with
`Accept-Ranges: bytes` and byte-range support. The page's Play sends
`{"action":"play","host_audio":false}` so the host device stays silent, and the
page's `PreviewAudioSink` loads a 10 s window from the playhead, anchors the
`HTMLAudioElement` once its decode begins and re-anchors only on >1 s drift with
a cooldown. Measured on Debian: a 2 s window is 384,044 bytes, mean −18.8 dB,
max −4.2 dB; in Chromium the element played (paused false, readyState 4) and
tracked the host playhead within about 0.2 s.

**The Assistant uses the real host harness.** The host publishes
`/api/assistant/status` (every available harness and path), accepts the page's
chosen harness kind on `/api/assistant/connect`, broadens its install search to
match the desktop and versioned Node roots, adds `cmd acp` as
`Command Code (ACP)`, passes `LD_LIBRARY_PATH` to the MCP `or` process and
translates the web profile's `acp-command-code` provider to the `commandcode`
provider the `acp` profile registers. On Debian the host connected with
`deepseek/deepseek-v4.1-flash` through `commandcode`, and a prompt answered
`OK`. The desktop panel connects the same way; its first prompt was still
pending when the run ended and is recorded as unverified.

**3D scenes and companion renders reach the timeline.** The editor's **3D**
tool creates a glTF 2.0 scene in-app (cube/sphere/torus, colour, turntable or an
animated spin/pulse/wave clip) or takes an existing `.gltf`/`.glb` path. The
Web host writes the generated scene beside the project and starts the Three.js
companion (`POST /api/3d/render`, `GET /api/3d/status`); the desktop uses the
native bridge path. When the job finishes the window imports the `.webm` and
inserts it at the end of the first unlocked video track, so preview and export
see a normal clip.

**Keyframes, curves and speed ramps.** The inspector's ANIMATION channels now
draw a draggable time-by-value graph below their chips, sampled with the engine's
easing functions; dragging moves time and value, pressing empty space adds a
point, and the selected point exposes easing chips and Remove point. A **Speed
ramp…** action beside Playback speed splits a media clip into four equal pieces,
assigns stepped rates, stages and repacks them into one contiguous run using
ordinary commands.

**Multi-project tabs on the page.** The host workspace holds several live
projects (`Vec<WebProjectEntry>` with an active pointer); `/api/projects/activate`
moves it, every `/api/query` and `/api/command` envelope is routed by its
`project_id`, `/api/session` carries the `tabs` list, `/api/close` accepts a
`project_id`, and the page's tab title is an actionable semantics button. The
browser opens a second project as a tab, switches between tabs with independent
revisions and undo history, and restores the tab list after reload.

## 2026-12-19: native 3D scenes, matting and beats are host work

The page speaks to the same host loop for the new creative capabilities:
`POST /api/3d/scene/preview` returns a PNG rendered by the host's native wgpu
scene renderer for a scene JSON and time; `POST /api/3d/scene/add` and
`POST /api/3d/scene/update` validate a scene document and add/update it as live
`Scene3d` media through the canonical media/timeline command path (revision
checked); the timeline's `3D` tool opens the scene panel on both surfaces. The
inspector's background removal fields and the BEATS card dispatch the same
`or timeline set-clip-visual --background-removal` / `or timeline detect-beats`
commands used by the CLI and Assistant, and `/api/query`/`/api/command` return
the resulting clip settings and markers. The host owns model installation
(`matte models` / `beats models`), inference and beat analysis; the page never
runs a model in the browser, and a missing model is an actionable refusal from
the host. Both surfaces share the schema-18 scene store and schema-19 background
removal fields, and preview/export remain host-rendered.

The 2026-12-19 verification drove the served page in Chromium at 1600×1000 and
again at a 390×844 touch viewport over the WireGuard address
`http://10.8.0.1:8737/` (no horizontal overflow; touch taps opened the 3D and
Assistant sheets, and Next frame advanced playback). Project creation through
the command palette wrote a new host file and switched `/api/session`; opening
the scratch project, selecting clips, deleting/undoing/redoing on the timeline,
and reloading preserved revision state. The 3D panel loaded a GLB, changed
object/camera values, rendered a preview PNG, and saved Add/Update scene
results; the Inspector applied IS-Net background removal and saved it, and the
audio Inspector's BEATS card detected the 228-beat Beat This! grid and saved the
markers. The Assistant panel listed the vision model, created/renamed/deleted
sessions, and an export advanced queued→running→succeeded (780/780 frames).
Two web-only defects found in that pass were fixed: `scene3d` media sources now
map to `or-scene3d://` / "3D scene" instead of failing the media page, and
`timeline.clips` pages now hydrate clip facts (`hasAudio`, playback, format,
animation) so audio BEATS is reachable. An exact-base save while another
surface had moved the host file is refused with the normal 503 conflict, not
silently overwritten.

## What it deliberately does not do

- **No authentication.** A token or login was refused for this branch: the surface is
  opt-in, it binds the machine's interfaces on purpose so a VPN peer reaches it, and
  the person who enables it is the person who owns the network. Enabling the surface
  is the consent.
- **No second editor.** The page carries no timeline logic. Every mutation is an
  `ApplicationRequest` dispatched into an `or_ipc::SharedProjectHost`, and two
  surfaces editing the same path share that handle, so the rules of an edit live in
  exactly one place.
- **No arbitrary file server.** Media is served as bytes for a `MediaId` the project
  itself names, honouring one byte range. Host-path prompts (open project, media
  import, folder import, relink, captions, OTIO) send a path to a narrow host action,
  not to a general read route.
- **No export on the client.** Export runs on the host and writes where the host
  writes; `POST /api/export/start` is the host's own job. The original media file
  stays on the host, unmodified. The download route serves back only a destination
  this surface started.
- **No import pipeline of its own.** An uploaded file is written beside the project
  and handed to the window's importer; the probe, the catalogue asset and the
  revision check stay in the application crate.

### A browser exports through the same sheet, and the page now reads what it selects

`Control+E` on the page opens the window's export sheet (same widget, same
handler); `Continue` runs the same export path. The sheet's format rows are the
engine's capability list, so a browser sees exactly the formats the host can write:
on 2026-12-14 the sheet offered **ProRes (QuickTime)**, and choosing it wrote a
10 s 1080p `.mov` that `ffprobe` reads as prores + pcm_s16le
(`docs/evidence/2026-12-14/prores-in-quicktime-from-the-page.md`). A browser export now reaches the
host and completes: `POST /api/export/start` queued, `POST /api/export/status`
reported `succeeded` at 150/150 frames with "This delivery is already this render
byte for byte, so nothing was encoded again" — the job reused the existing
delivery, which is why no new file appeared. The sheet's Cancel and Continue rects are
`1005,851 70×32` and `1082,851 88×32` in a `726,294 468×613` dialog at
1920×1200, and which rect selects which profile is still read by guesswork (a
pass that clicked a different preset row started no job). Finishing the loop took
one more click: the receipt's own action, a 68×18 node at the snackbar's left
edge (`65,1167`; the other is the 40×40 close at `1884,1147`), downloaded
`Demo.mp4` (6,576,755 bytes, 5.013 s) through `/api/export/download`. The page
names a node by its text content, not by `aria-label`: every node in the sheet
and the receipt has an empty `aria-label` and its words as children. `OrSnackBar`
now also states the action's label explicitly, and the widget lane pins it, so a
reader does not have to read a text node.

Titles are authored from the page. The timeline's create menu had ten items with
no accessible name (empty `aria-label`, no text), so nothing could choose one; each
item now states its label, and the title sheet's textarea takes real typing:
`Opencut Reinforced` typed there, `Add` pressed and `Ctrl+S` wrote a title clip to
`/project/timeline/tracks[2]/clips[0]/content/text` at revision 38
(`docs/evidence/2026-12-14/titles-from-the-browser.md`). The compositor drawing
that title in preview and export was not separately measured.

The page owns project lifecycle on the host. It creates a project, opens a host
path, closes a clean or saved project, writes **Save As** to a host path and reopens
the last tab after a reload. The host's project workspace lives in
`crates/or_app_bridge/src/api/web_surface.rs`, with `/api/projects`,
`/api/projects/create`, `/api/projects/open`, `/api/projects/save-as`, `/api/close`
and `/api/session`. A project selected in both the window and the page attaches to
the same canonical `ProjectHostHandle`; a project only the page selected closes with
the page's active host. The browser's recent list is kept in `localStorage`
(`or.recent-projects.v1`); the host's active project is restored on reload. The old
browser refusal in `_checkFileLifecycleAvailable` is no longer reached because
`WebExportPicker` supports file lifecycle actions.

The page's caption import/export, host narration, browser recording and generated
music are described in the bullets above. On the page, the host's Local speech engine
panel starts and stops an engine-owned loopback process, streams its log, offers the
custom start command and enrols a browser-chosen reference clip as a cloned voice
while the engine runs; the host stores that reference and re-enrols a missing clone
when the voice list is read after a restart. Cloud voice providers remain a desktop
action. **Record voice…**
records a take with the browser microphone through MediaRecorder; the host stages the
bytes, and the ordinary media import and VoiceoverApplier path adds it to the timeline.
The desktop dialog's **Save as sample** action is not on the page.

The Library's **Sound → Add to project** path also runs on the page. On a fresh
`Library UI Test` project, selecting Tick's **Add to project** advanced the host
session from revision 0 to 1 dirty; the host media query returned the imported
`or-sfx-tick` item (5,804-byte, 0.06 s WAV from the app-support `library-sounds`
folder, media id `f623b2ce-881c-4645-82d9-93f13e9f718e`). The test project was
discarded and the showcase reopened. Log `/tmp/or-ui-library-add2.log`; screenshot
`/tmp/or-ui-library-add2-after.png`.

The Text tool's four actions are real: `Add text track` added T2 to a timeline
that already held V1, A1 and T1, and `Ctrl+Z` took it back (`revision 35`,
`dirty:false` after save).

Advanced settings exposes the container and codec rows explicitly (MP4, WebM,
Matroska, WAV, PNG sequence, Quality/Faster, the resolution chip); "PNG sequence"
wrote a complete 150-frame `Demo-frames/` at 1920×1080 with its plan file (that
measurement drove the desktop sheet). The served app's own sheet no longer offers
that row (commit `0fb4928a`): the download route serves one file, so a folder a
browser cannot save would end in a receipt whose download cannot work; the
desktop sheet keeps the format. Measured on the served sheet at `1280×1080` on
2026-12-14: semantics came up only after the `flt-semantics-placeholder` was
clicked from page script (`el.click()`), not after a Playwright tap or a CDP
`Accessibility.enable`. The sheet then held 23 rows in simple mode; clicking the
`Advanced settings` node (its centre measured at `504,653`) grew it to 35 rows,
and the toggle's text became `Hide advanced settings`. Neither mode had a row
named `Image sequence` or `PNG sequence`, `Keep every pixel` stayed present, and
the folder note ("A PNG sequence writes a folder on the host, which a browser
download cannot carry…") stayed visible in both.

Later on 2026-12-17, commit `8a75148c` made PNG sequence reachable from the
page again: the host packs a sequence folder as one ZIP for the download route,
and `9277c7a7` keeps the temporary archive inside the reviewed temp-path policy.
Commit `64aef1cc` gives each Web sequence export its own fresh sibling folder
(`<suggestedName>-<UTC milliseconds>`), so a rerun does not land in a filled
folder; the sheet still has no folder chooser and does not remember a prior
folder after a reload. The 2026-12-14 note above describes the earlier build
only. See
[the sequence receipt](../evidence/2026-12-17/the-page-downloads-a-sequence.md).

The File menu drives project interchange both ways from the page: "Export Timeline
as OTIO…" downloads an OTIO timeline with the tracks and frame counts, and "Import
Timeline from OTIO…" prompts for a host `.otio` path and adds its tracks and clips
through the host importer. The import is verified in the 2026-12-16 receipt
(`docs/evidence/2026-12-16/the-browser-owns-the-project.md`).

The audio-only row exports too: "Audio only" wrote `Demo.wav` beside the project
(48 kHz stereo PCM, 5.000 s, mean −23 dB — the mix, not silence).

The sheet's rows are named by their text and are siblings of the dialog's `Alert`
node in the DOM, which is why reading only the `Alert` group made the sheet look
empty. Their geometry is not stable: one measurement put "Share or upload" at
`y=384` and "Keep every pixel" at `516`; a later one, on the same viewport after a
rebuild, put the same rows at `406` and `538` with the actions at `945`. A driving
script should find a row by its text prefix (`"Keep every pixel"`) and click the
node's centre instead of a remembered coordinate. Clicking by remembered geometry
is how an earlier probe closed the sheet without starting a job.

Driving the rows past the one shipping case is underway: the browser's sheet
started a lossless delivery when a probe selected "Keep every pixel" and clicked
the `Continue` action, and the host wrote `Demo.mkv` beside the project (29,392,459
bytes; the core probes it as `ffv1` video 1280×720 plus `pcm_s16le` audio, 5 s).
The probe itself waited for an automatic download and saw none, because a browser
export downloads from the receipt, not when the file lands — the earlier MP4 run
clicked the receipt's action to get its file. Later runs of the lossless row did
not surface a node whose text begins "Download" in the page's semantics within 45
to 180 seconds of submitting, even though the host wrote the file each time; the
route behind that action does work when fetched directly (200,
`video/x-matroska`, 29,392,459 bytes, same sha256 as the host's copy). Whether the
snackbar is drawn late, drawn without a semantics node, or skipped on this profile
is open.

That export was blocked before by a real defect, not by the sheet: the page's
gateway asked the host for 200-row pages while the core caps every paged read at
100 (`MAX_MEDIA_PAGE_SIZE`, `MAX_TIMELINE_CLIP_PAGE_SIZE`,
`MAX_TIMELINE_MARKER_PAGE_SIZE`, `crates/or_core/src/application/mod.rs:63-65`),
so `timeline.clips` answered 409 `INVALID_ARGUMENTS` and the page could select a
track but not read it — "OR could not read that request. Nothing was changed".
`apps/or_app/lib/project/remote_project_gateway.dart` now pages at
`_hostPageLimit = 100` and clamps callers, held by
`apps/or_app/test/remote_page_limit_test.dart`. Receipt:
`docs/evidence/2026-12-14/the-page-asked-for-more-than-the-host-has.md`.

Still open: a `GET /api/preview/frame` for a position the runtime has not
published yet answers 409 `WEB_PREVIEW_NOT_READY`; the page treats it as a
refresh, but it is a request the page need not make.

## A library row is not a tap target (corrected 2026-12-14)

The page's Play button moves the playhead when clicked from Playwright
(`00:00:00:00` → `00:00:02:23`), so pointer input reaches the served editor. A media
**row** has no tap handler at all: clicking `tiny_still.tiff`'s name at
`(112–343, 191–203)`, the thumbnail band left of it, or the row's second line selects
nothing (the inspector stays empty and the video track at `V1 · 2 clips`) because
insertion is a button, not a row gesture —
`EditorMediaLibraryItem` exposes `media-add-timeline-<id>` (`Icons.playlist_add_outlined`,
tooltip `Add to Timeline`) plus a drag handle and the `media-actions-<id>` menu
(`apps/or_app/lib/screens/editor_media_library.dart:683`). A dense scan of the row's right side — x = 220…560 across the
title line and the two lines below it, then x = 260…380 down the row's full height
(y = 182…262) — also changed nothing, and a drag from the title onto the timeline left
`V1 · 2 clips`. The library card's right edge at a 1280 viewport sits around x ≈ 347
(pixel trace at y = 196: card surface 28 up to 350, then the neighbouring pane's
luminance 76–225), so the card is ~240 px wide and the narrow layout in
`EditorMediaLibraryItem.build` (`apps/or_app/lib/screens/editor_media_library.dart:832`,
`final narrow = constraints.maxWidth < 270`) moves `actions()` to a second row that a
blind coordinate click never landed on. Flutter web's semantics tree stayed empty on
this build (0 `flt-semantics` nodes), so `Add to Timeline` was never actually pressed:
inserting a still from the browser remains **unverified**, with the button key
`media-add-timeline-<id>` as the exact target and the card's rendered action rect as
the first thing a screenshot-guided probe should read.

## What the served editor exposes to a script (2026-12-14)

The window now asks for the semantics tree on web at startup
(`apps/or_app/lib/main.dart`, `SemanticsBinding.instance.ensureSemantics()` when
`kIsWeb`), so a served page carries a real accessibility tree: 134 `flt-semantics`
nodes on the Demo project, with `File`/`Edit`/`View`, the transport, and every
media row reachable by role and label. Before that, a page was canvases with text
in them and nothing to aim at — `0` semantics nodes, no placeholder appearing.

**A media row used to be one merged button that swallowed its own actions.** The
row wrapped the whole card in a `Tooltip`, whose `Semantics` node merges its
descendants: the row *and* the drag handle, "Add to Timeline" and the actions menu
became a single node, so a pointer click anywhere on the row hit that merged node
(which has no tap action) and "Add to Timeline" answered nothing — measured by
clicking x = 8…312 across the `tiny_still.tiff` row at 304 × 57. The fix moved the
tooltip inside `metadata()` (`editor_media_library.dart`), leaving the card a plain
container; the actions are now siblings of the row's text, and the panel's insert
gate (`insert != null && snapshotMatches && currentPreviewState != null`) was
observed turning true a few seconds after load — `insert=true match=true
preview=true` in the host's log.

## Where it lives

| Piece | Path |
|---|---|
| Socket, routes, byte ranges, SSE, compression, ETag and bundle serving | `crates/or_web/src/{http,server}.rs` |
| The page | `apps/or_app/lib` Flutter app (web target), staged as `data/web` from `apps/or_app/build/web` by `scripts/stage_web_bundle.sh` |
| Flutter Web PWA assets and bootstrap | `apps/or_app/web/{index.html,manifest.json,flutter_bootstrap.js,sw.js,offline.html,icons}` |
| Web-only host/device Files screen, upload queue and download dialog | `apps/or_app/lib/screens/{web_files_screen,web_download_dialog}.dart` |
| Resumable transfer, low-data and IndexedDB cache | `apps/or_app/lib/project/{web_files,web_upload}.dart`, `apps/or_app/lib/support/{web_low_data,web_media_cache,web_download}*.dart` |
| Shared host handle | `crates/or_ipc/src/live_host.rs` (`SharedProjectHost`) |
| Toggle, frame relay, address choice | `crates/or_app_bridge/src/api/web_surface.rs` |
| Settings row | `apps/or_app/lib/screens/web_surface_panel.dart` |
| Project lifecycle, shared host handles, host actions | `crates/or_app_bridge/src/api/web_surface.rs`, `crates/or_ipc/src/live_host.rs` |
| Gateway verbs | `apps/or_app/lib/project/{project_gateway,project_gateway_factory_web,remote_project_gateway,rust_project_gateway}.dart` |
| Upload + import plumbing | `crates/or_web/src/{http,server}.rs` (`MediaImportHandler`), `apps/or_app/lib/project/{web_media_import,web_surface_transport,web_export_picker}.dart` |
| Host Assistant, DSH overlay and workspace | `crates/or_web/src/assistant.rs`, `apps/or_app/lib/assistant/{assistant_remote_client,assistant_client_factory_web}.dart` |
| Host speech (system/local voices and local-engine controls) | `crates/or_web/src/{tts,server}.rs`, `apps/or_app/lib/{production/voiceover_dialog.dart,production/voiceover_factory_web.dart,project/local_tts_engine_gateway.dart}` |
| Browser file dialog | `apps/or_app/lib/support/browser_file_picker{_stub,_web}.dart` |

## Verified from a second machine over WireGuard (2026-12-09)

The package `0.1.32+d62e4bbf66e4` was installed on the Debian host and the surface turned on
from its own Settings row, which is the only way to turn it on — there is no CLI verb and no
config file; the switch state lives in the running app.

From the macOS peer on `10.8.0.1:8737`, over WireGuard:

- the page (`200`, `<title>OR — remote editor</title>`) and its assets;
- `/api/session` with the project's real `project_id`, instance and revision;
- `/api/preview/frame?numerator=0&denominator=24000&max_width=1280` as a 640×360 PNG whose
  sha256 is identical to the same frame asked for on the host —
  `27de4e7fb4b67889bed712005dd0f9838adc44382760715126fd282ad4483110`;
- `POST /api/command` `project.rename` returning `after_revision 2`, and the host's own
  `/api/session` then reading the new name from its side;
- a replay of the same command with the stale revision answering **`409`**.

**The firewall is part of the setup, not a bug.** This host's ufw policy is `DROP` and every
private service is opened per interface (`3080/tcp on wg0 ALLOW`, `8765/tcp on wg0 ALLOW`, …).
The surface needs the same line:

```
sudo ufw allow in on wg0 to any port 8737 proto tcp comment 'huou07 private app access'
```

Without it a peer on the VPN times out while `curl` from the host itself answers `200` — the
symptom looks like a bind failure and is not one.

### When the port is up

The server starts when a project opens and the stored preference asks for it, not
at window launch: a cold launch of the demo project was answering on 8737 after
64 s on 2026-12-14, while the window was already painted. Until then a connection
is refused; it is not a missing toggle.

A launch after an unclean stop is the one time the surface does not come up on
its own. The host keeps the unsaved changes in a recovery file beside the project
(`.demo.orproj.or-recovery`) and the window opens the recovery screen instead of
the last tab, so no project is open and nothing is serving — the page then shows a
refused connection rather than a broken editor. Choosing the recovery opens the
project and starts the surface like any other project; discarding the recovery and
opening the project does the same. Measured on 2026-12-14 while restarting the
host: a launch with the recovery file answered nothing on 8737 for minutes, and the
same launch after discarding it was answering in 45 s.

## Following the host across a restart

The page's event stream ends silently when the window process goes away, so the
page heartbeats `/api/session` every five seconds and, when an answer fails, polls
the same route until it names a project and reloads. Measured 2026-12-14 by killing
and relaunching the window under an open page: one reload once the host answered
(about 50 seconds after launch), and an editor on the same project afterwards. The
desktop window is unchanged; this arm is web-only.

## Projects on the host (2026-12-16)

A browser chooses which project the host has open; it is not limited to following
the desktop window. The page drives `WebProjectHosting` over `/api/projects`,
`/api/projects/create` and `/api/projects/open`, closes the active project through
`/api/close`, copies it with `/api/projects/save-as`, and reads `/api/session` for
the current project. The host keeps one `SharedProjectHost` per canonical project
path and returns that handle to the window's `ProjectHostHandle`, so a path opened in
both surfaces is the same live project. A page-selected project is owned by the page's
workspace; switching it closes only that owned host.

The host can serve while no project is open, and the page's Home screen creates or
opens one. The browser keeps its recent list in `localStorage` and restores the host's
active project after reload. The measured paths, revisions and project hand-offs are
in `docs/evidence/2026-12-16/the-browser-owns-the-project.md`.

## Failure states

| State | What the person sees |
|---|---|
| `WEB_BIND_FAILED` | "Port N is already in use on this machine." The switch stays off. The sentence is the table's, with the typed port appended. |
| `WEB_INVALID_ADDRESS` | The row names the bad host and the port it was given. |
| No project open | "Open a project to serve it to a browser on this network." No switch. |
| Session closing | Routes answer `503 WEB_SESSION_CLOSING`; the page shows the host's own message. |
| Preview unavailable | `/api/preview/frame` answers `503 WEB_PREVIEW_UNAVAILABLE`; the viewer shows the placeholder instead of a broken image. |
| Stale revision | `409` with the current revision; the page reloads the timeline rather than overwriting. |
| `WEB_PREVIEW_NOT_READY` | "The viewer has not drawn a frame at that position yet. Move the playhead and try again." |
| `WEB_INVALID_TIME` | "The playhead is at a time this build cannot ask for. Move it and try again." |

### Reachability and probe notes (updated 2026-12-16)

- **No Settings entry, and the shortcut was not reproduced.** The AX tree of the
  served page (`Accessibility.getFullAXTree` over CDP) contains no node named
  `Settings`, and neither the rail nor the canvas paints one. It is not unreachable:
  the app-wide activators (`apps/or_app/lib/shell/app_shell.dart`) bind `Ctrl+,` to
  `OpenSettingsIntent` and `Ctrl+E` to `ExportProjectIntent`, and a measured page run
  did open the export sheet with `Ctrl+E`, so the chord path exists; the Settings
  probe's key press produced nothing, which is more likely a focus/aim problem than a
  missing binding. The Export-formats panel it holds is therefore still unmeasured
  from a browser rather than known missing.
- **A probe must switch the page's semantics on, and a placeholder click alone is
  not enough.** The served page carries no `flt-semantics` DOM until the browser asks
  for the accessibility tree: click the `flt-semantics-placeholder`, then also call
  `Accessibility.enable` / `Accessibility.getFullAXTree` over CDP. A run that skipped
  the CDP half saw zero labelled nodes and read that as "the page has no Settings",
  which is the same class of mistake as reading a missing label as a missing control.

The Settings entry remains a product gap rather than a probe problem: the window has
a control the page does not. The semantics paragraph is a probe precaution; the clip
menu now opens from a secondary click and the strip's Clip actions button.

## Gaps on the page (2026-12-16)

Resolved since this list by the restored Flutter Web UI (2026-12-20): browser
host/device file browsing, resumable uploads and range downloads are now a Web-only
Flutter screen, and low-data mode, IndexedDB caching and the PWA shell are present.
The notes below remain historical for their dated measurements; the restoration
receipt records what was verified and what remains unverified.

- **Cloud TTS on the page**: the Generate voiceover dialog can
  list, install, start and stop the host's local speech engine, refresh the custom start
  command, stream the engine log, speak through its installed voices and enrol a
  browser-chosen reference clip as a cloned voice while the engine runs. Cloud voice
  providers remain desktop actions. Generated music runs through the page's own
  synthesizer; browser recording is recorded in
  [the recording receipt](../evidence/2026-12-16/the-page-records-a-take.md).
- **Recorded samples on the page**: **Record voice…** adds the browser take to the
  timeline; the desktop dialog's **Save as sample** library action (and using that
  sample for a personal voice) is not on the page.
- **PNG-sequence destination on the page**: the Web export sheet offers PNG sequence
  and downloads one host-built ZIP. The page has no folder chooser and does not
  remember a prior sequence folder across reloads; each export gets its own fresh
  sibling folder, `<suggestedName>-<UTC milliseconds>`, so a rerun does not land in
  a filled folder, but frames cannot be reused from the earlier folder. See
  [the page downloads a sequence](../evidence/2026-12-17/the-page-downloads-a-sequence.md).
- **Browser Settings/Export** controls are verified by keyboard chords and direct
  probes, not by a named accessibility node for every control.
- **Desktop Assistant first reply** after the provider normalisation was still
  pending when the desktop run ended; the Web prompt reply is verified.
- **Speed ramp** is a stepped four-piece ramp (ordinary clips); an arbitrary
  continuous time-remap curve is not stored.
- The page's still-frame request can ask once for a frame the runtime has not
  published yet and receive the expected `409 WEB_PREVIEW_NOT_READY`; the viewer
  retries.

## Verification

- `cargo test -p or_web` — unit lanes (ranges, content types, request parsing) and
  integration lanes over a real socket (65 tests at the 2026-12-20 restoration):
  query parity, a command reaching the live project, `409` on a stale revision,
  206/416/whole-file media, SSE `project_changed`, save, 404/405, port release,
  frame relay `503`/`400`, media paging, staged Flutter asset types/compression/
  ETag/immutable caching, canonical web/PWA icon sizes, upload/browse/download
  routes, and a 404 for `/` with no staged bundle.
- `cargo test -p or_app_bridge --test web_surface` — lanes through the app's own
  handle: start/stop, idempotent start, invalid address, a rename over HTTP reaching
  `handle.summary()`, API health and no fallback page without a staged bundle, save
  writing the file on disk, the frame relay's three answers, and a malformed body.
- `flutter test test/settings_screen_test.dart` — the Settings row's lanes, including
  the 200 % text phone layout and the refusal when the port is taken.
- `flutter test test/widget_test.dart` — the shell's own lane opens a recent project,
  reaches Settings by `Ctrl+,` (the editor draws no rail), turns the switch on and
  asserts the gateway was asked for `0.0.0.0:8737`.
- `flutter test test/music_service_test.dart` — three lanes, including rendering the
  same WAV in memory for a surface with no filesystem to write to.
- `cargo test -p or_app_bridge --test refusal_sentences` — every code this surface can
  answer with has a sentence in `projectErrorMessage` (15 lanes).
- 2026-12-16 at `d3b03f86` (the Assistant reconnect increment): the full
  `scripts/acceptance.sh` gate returned `PROJECT_ACCEPTANCE=PASS` with seven
  UNVERIFIED hosted-CI/owner lanes (or_render, or_audio, or_ai,
  or_whisper_provider, platform-verification, release-gate, packaging). Every
  selected lane passed: repository hygiene (2 101 files), Rust fmt, clippy and
  tests, the Flutter format/analyze/test lanes, the performance budget, the bounded
  Linux UI preflight under Xvfb, the Dart formatter, and the pinned secret scan
  (log `/tmp/or-acceptance-reconnect.log`). The earlier 2026-12-16 gates at
  `f246c52c` and `776412b5` passed the same selected lanes (the earlier run recorded
  1 543 tests; the full Flutter run at `f246c52c` recorded 1 544 passed, 6 skipped),
  and that day's first run at `2b885f3d` failed only Dart formatting, fixed in
  `776412b5`. The
  [browser receipt](../evidence/2026-12-16/the-browser-owns-the-project.md) and the
  [showcase receipt](../evidence/2026-12-16/the-showcase-ships.md) list the UI runs.
- 2026-12-15 at `b4c09c65`: the earlier acceptance run
  (`PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes) included the same test
  lanes after the launch arm was moved onto `projectErrorMessage`.
- 2026-12-17 at `9277c7a7` (PNG-sequence Web export plus temporary-archive cleanup):
  the full gate returned `PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes;
  repository hygiene (2 109 files), Rust fmt/clippy/tests, media probes, performance
  budget, Dart format (444 files, 0 changed), analysis and Flutter widget tests,
  bounded Linux UI preflight, and pinned secret scan passed (log
  `/tmp/or-acceptance-pngseq2.log`). The first run at `8a75148c` failed only the
  core temp-path policy because the server's temporary ZIP destination had not been
  reviewed; `9277c7a7` added the zip guard/cleanup and the reviewed entry. See
  [the sequence receipt](../evidence/2026-12-17/the-page-downloads-a-sequence.md).
- 2026-12-17 at `0e2ddd59` (host persistence for cloned local voices): the full gate
  returned `PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes; repository hygiene
  (2 110 files), Rust fmt/clippy/tests, media probes, performance budget, Dart format
  (444 files, 0 changed), analysis and Flutter widget tests, bounded Linux UI preflight,
  and pinned secret scan passed (log `/tmp/or-acceptance-clonepersist.log`). See
  [the clone-persistence receipt](../evidence/2026-12-17/the-host-remembers-a-clone.md).
- 2026-12-17 at `64aef1cc` (fresh Web PNG-sequence destination): the full gate
  returned `PROJECT_ACCEPTANCE=PASS` with seven UNVERIFIED lanes; repository hygiene
  (2 111 files), Rust fmt/clippy/tests, media probes, performance budget, Dart
  format (444 files, 0 changed), analysis and Flutter widget tests, bounded Linux
  UI preflight and pinned secret scan passed (log `/tmp/or-acceptance-pngdest.log`).
  See [the sequence receipt](../evidence/2026-12-17/the-page-downloads-a-sequence.md).

The local package is built from this branch only; nothing is pushed, tagged or
released.

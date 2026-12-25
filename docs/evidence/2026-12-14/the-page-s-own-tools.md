# The page's own tools: what the rail opens

Measured 2026-12-14 on the live host at `http://127.0.0.1:8737/` with Playwright,
1920×1200, after clicking the canvas so the page owns keyboard focus.

## The rail

The rail carries six tools at `y=119`: `33` Media library, `84` Titles and
captions ("Text"), `135` Audio tools, `185` Illustration video (MotionScene),
`236` Scopes, `287` Levels. The first three were the only ones an earlier probe
saw; the last three appear once the window is wide enough, and a `File` click
re-lays them all out.

## Titles and captions (Text)

Opens four full-width actions: `Add text track` (`160,241`),
`Add caption track` (`281`), `Import captions…` (`321`), `Export captions…`
(`361`), under the copy "Titles and captions live on their own tracks. Select a
clip to edit its content and formatting in the inspector."

`Add text track` works, and an earlier reading of this receipt was wrong: it said
the timeline stayed at two tracks, because the track-header column was filtered to
`y<1000` while the headers run lower. Counting `Move track …` buttons instead of
guessing from a filter: before the click the timeline held V1 (`900`), A1 (`958`)
and an existing T1 (`1016`); after it, T2 appeared at `1074`. Undo
(`Ctrl+Z`) removed T2, leaving V1/A1/T1, and Save wrote the clean state
(`revision 35`, `dirty:false`). The lesson is in the receipt so the next probe
starts from the header buttons rather than a window of the panel.

## Illustration video (MotionScene)

Opens a scene composer rather than a clip list: `Open a scene, drawing or
animation` (`132,159`), `Import PNG cutout` (`172`), `Import a folder of frames as
an animation` (`212`), `Refresh library` (`252`), `Create from code` (`292`), and
title-card presets — `Headline, rule and one supporting line` (`68,316`),
`Lower-third name and role` (`168,316`), `Sign-off, rule and one call to action`
(`66,348`), `Pull quote with an attribution line` (`168,348`) — plus asset
categories (background, people, nature, animal, vehicle, object, text, shape,
icon, chart, effect, motion), `Add text`/`Add asset` (`84,735`/`236`), and the
note "No motion assets yet. Import a PNG or save a composed scene."

Choosing a title-card preset and pressing `Add text` composed a scene but wrote
nothing into the project: the file kept `revision: 32` and 3 clips when saved
afterwards. On this page the composer is a scene editor whose output needs its own
"save a composed scene" step before the timeline can hold it.

## The timeline's own + menu

The timeline's add control is a 40×40 button at `989,812` labelled "Add a track,
title, captio…". Clicking it took the page's `flt-semantics` count from 130 to 16, which stayed 16
at +1.5 s, +3 s and +6 s; `Tab` did not restore it, `Escape` did (132, then 130
after a click-away). The count is not a collapse: while the popup route is open
the page publishes the *menu's* scope, and the menu was there — `role=menu` at
`785,664 224×528` and ten `role=menuitem` rects. What was missing was their names:
every menuitem had an empty `aria-label` and no text, so a reader or a driver saw
ten anonymous rows and could not choose one. The items now wrap their child in
`Semantics(label: …, excludeSemantics: true)`; after the rebuild each menuitem
carries its label (`aria-label` "Add video track" … "Export captions (SRT)…"),
and the widget lane's "the timeline create menu announces every item by name"
pins six of them.

With the names readable the title workflow drove from the browser: the menu's
`Add title` opened the sheet (a `textbox` titled "Title text / Enter text", the
duration and font-size inputs, font/weight/alignment, colour, position, opacity,
line height, tracking, a "Background box" switch, Cancel/Add), `Opencut
Reinforced` was typed into the focused textarea, `Add` was pressed, and
`Ctrl+S` wrote revision 38 whose
`/project/timeline/tracks[2]/clips[0]/content/text` is "Opencut Reinforced" —
a title on T1, added and saved from the page.

## Captions, chosen nowhere

The Text tool's `Import captions…` (`160,321`) and `Export captions…` (`160,361`)
both opened a picker that a browser cannot have: the web picker throws
`UnsupportedError('a browser cannot pick a caption file on the host')`, which fell
into the generic catch and read "The selected caption file could not be imported"
— as if a file had been chosen and failed. Both flows now catch `UnsupportedError`
first and say what is true: "Choosing a caption file needs the machine that owns
the project: pick the .srt in the window, then the page follows the project it has
open" and "Saving a caption file needs the machine that owns the project: export it
in the window". Measured after the rebuild: the first appears on `Import
captions…`; the second appears after `Export captions…` → the format dialog
(`SubRip (.srt)` `548`, `WebVTT (.vtt)` `596`, `Cancel`/`Continue` `668`) →
`Continue`. The widget lane's "a caption chosen nowhere says why on the page"
pins the import sentence.

## Creating and opening a project from the page

The home screen's `New project` (`500,506`), `New Project` (`483,625`) and
`Open Project` (`626,625`) each carry the `aria-label` "Project file access is
unavailable in this build." — the page states the limitation before a click, which
is the right shape. The shell's path for a picker that throws anyway (a build with
no dialog) used to fall through to "The new project could not be created"; it now
says "Creating a project needs the machine that owns the project: create it in the
window, then the page follows the project it has open. Open another project the
same way." That sentence is pinned by the widget lane "a project created nowhere
says why on the page"; it was not separately observed on the page because the page
disables the buttons instead.

Closing a project from the page used to brick the host: `Close project` (`1069,69`)
set the bridge's closing flag through the route it shares with the window's own
flow, `/api/session` then answered `WEB_SESSION_CLOSING` ("project host is
closing") even after the recent row "The project this window has open" was
clicked, and only a window restart reopened `Demo` (revision 38, session restore).
The page cannot release that state, so `AppShell._closeProject` now refuses on the
web with "Closing needs the window that owns the project: close it there and the
page returns to its Home." Measured on the page after the change: the sentence
appears, and `/api/session` still reports `Demo` (`dirty:false`) rather than a
closing state. The page still follows a project; it does not switch or close one.

## The Audio tool, and the crash that its first click caused

The Audio tool (`135,119`) offers `Add audio track` (`160,241`), `Import audio or
video…` (`281`), `Record voice…` (`321`), `Generate voiceover…` (`361`),
`Generate music…` (`401`).

`Generate voiceover…` opened its dialog and the dialog's header carried the line
"Each non-empty line becomes one narration clip and one caption at its exact
duration. Narration runs offline: an installed macOS voice, or a local speech
server with voice cloning. Nothing is uploaded." — inside the dialog, two banners
read "The voice list could not be loaded: Unsupported operation: _Namespace":
`dart:io`'s `Platform` reached from the browser, because the voice list is loaded
through the host platform. A browser cannot have a macOS voice or a local speech
server, so `AudioToolFlows` now answers first for all three flows
(`apps/or_app/lib/production/audio_tool_flows.dart`, `_hostOwnsAudioFiles`):
"Generating a voiceover needs the machine that owns the project: the local speech
server and the recorder write beside it. This page follows the project that window
has open." Measured after the rebuild and restage: the notice appears at the page
(a full-width banner), no dialog, and no `_Namespace` banner.

The 409 console line a load produces is `GET /api/preview/frame?…max_width=1280`
answering `WEB_PREVIEW_NOT_READY` ("the runtime has not published a frame at that
position") for the first frame, before the preview runtime has published one; the
page retries.

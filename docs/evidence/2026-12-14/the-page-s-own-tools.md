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

`Add text track` was clicked three times in three runs and left the timeline with
its two tracks (V1, A1) unchanged each time, no new track header, no snackbar
inside the observed area; the button list looked identical afterwards. Whether the
action needs a title clip to put on the track, or the click is being swallowed,
is the next question for this tool — it is recorded here as **unexplained**, not as
working.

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

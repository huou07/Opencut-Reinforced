# A primary tap opens the drill-in on the live page

Page probe, 2026-12-14, Demo at revision 46, host on `http://127.0.0.1:8737/`,
Chromium 1920×1200, Playwright's own package from the npx cache
(`node /tmp/drilltap2.js`), semantics enabled by clicking
`flt-semantics-placeholder` from inside the page.

The compound clip sits on V1 at `5/1` (the previous receipt's measured node). The
probe read its ARIA button's box, clicked the box with the mouse (a role-based
`click()` is intercepted by the semantics layer: `<flt-semantics …> intercepts
pointer events`, so the probe used coordinates), waited, then clicked the
**Sequence contents** button the selection strip shows for a compound clip.

The page then rendered the sequence's own timeline:

```
- button "Back to the timeline"
- button "Add a video track"
- button "Add a audio track"
- button "Add a text track"
- button "Add a track, title, caption or marker"
- text: No timeline tracks
```

So the route that the widget lane pins (`a-primary-tap-opens-a-compound-clip.md`'s
"the selection strip opens a compound clip with one primary tap") also works on the
live page: one primary click on the clip, one on the strip's button, and the drill-in
is open with its own add-track controls. The earlier receipt's "Not measured: the
button on the live page" is closed by this one.

Two facts worth keeping: the strip's button is reachable by name (`Sequence
contents`), and the clip's own ARIA button must be clicked by coordinates because the
Flutter semantics layer swallows synthesized role clicks on the canvas.

## The double click, on the same box

A second run clicked the same compound button's box with `mouse.dblclick` (no
intervening click on the strip): three seconds later `Back to the timeline` is in the
page's tree, so the double-tap route works on the live page as well. The strip was
never touched in that run, so the panel was not opened by the first route.

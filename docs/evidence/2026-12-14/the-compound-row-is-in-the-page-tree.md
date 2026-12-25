# The compound clip's own row is a button in the page's tree

Page probe, 2026-12-14, Demo at revision 46, host on `http://127.0.0.1:8737/`,
Chromium 1920×1200 driven by Playwright's own package from the npx cache
(`node /tmp/axprobe3.js`), semantics enabled by clicking `flt-semantics-placeholder`
from inside the page. The tree is Playwright's ARIA snapshot
(`locator('body').ariaSnapshot()`), which walks node boundaries.

```
- button "Media Source range: 0/1 + 5/1 Timeline start: 0/1 Timeline duration: 5/1
          long720_h264_aac.mp4, starts 0/1, duration 5/1, spans 0/1 to 5/1, source 0/1"
- button "Trim start of long720_h264_aac.mp4"
- button "Trim end of long720_h264_aac.mp4"
- button "Sequence Duration: 5/1 Timeline start: 5/1 Timeline duration: 5/1
          Sequence, starts 5/1, duration 5/1, spans 5/1 to 10/1 Sequence"
- button "Title: Timeline start: 0/1 Timeline duration: 5/1 Text: , starts 0/1,
          duration 5/1, spans 0/1 to 5/1 Text:"
```

So the compound clip's row reaches the page as a node whose name is the same
`Semantics` label `editor_timeline_panel.dart:4553` builds (the row also appears in
the lane's text with its tooltip facts). The feature page's sentence saying it was
absent is corrected in the same commit.

Two earlier measurements said the opposite, and both were mine, not the app's:

- a dump that collected only `aria-label` attributes: Flutter web puts this label in
  the node's name/text, and the attribute is empty;
- a dump whose matching lines were sliced to the first fourteen: the compound row sat
  past the media rows and was cut before printing.

The lesson for page probes is recorded here because it repeated: print every match,
and read the accessibility snapshot, not the DOM's attributes.

# The strip's Clip actions menu opens from a live page

Page probe, 2026-12-14, after `flutter build web` and
`scripts/stage_web_bundle.sh apps/or_app/build/linux/x64/release/bundle apps/or_app/build/web`
staged the new bundle (the host reads `bundle/data/web`), and the host was restarted
from that bundle on `http://127.0.0.1:8737/`, Demo project. Chromium 1920×1200
driven by Playwright from the npx cache (`node /tmp/actionsprobe.js`), semantics
enabled by clicking `flt-semantics-placeholder`.

A plain click on the media clip selects it, and the selection strip then exposes
**Clip actions**: an ARIA snapshot lists it as `button "Clip actions"` (two nodes: the
strip's button and its tooltip), at `910,796`, 32×32. Clicking that box opens the same
menu the window's secondary click opens:

```
- menuitem "Split at playhead Ctrl+B" [disabled]
- menuitem "Duplicate Ctrl+D"
- menuitem "Delete Del"
- menuitem "Ripple delete Shift+Del"
- menuitem "Advanced clip actions…"
```

`Split at playhead` is disabled because the playhead sits at the clip's start, where
the core refuses a cut; that is the menu saying so, not a defect.

Before the change the button's only word was a tooltip, which a browser exposes as a
message on an unnamed node, so no name reached the page's tree. It is now wrapped in
`Semantics(button: true, label: 'Clip actions')`
(`apps/or_app/lib/screens/editor_timeline_panel.dart`), the same treatment
`sequence_contents_panel.dart` gives its close control, and the widget lane pins the
label in "timeline clip exposes an executable semantic activation".

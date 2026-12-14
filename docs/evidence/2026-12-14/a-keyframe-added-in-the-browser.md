# A keyframe added in the browser

Live host `http://127.0.0.1:8737/` serving Demo, Chromium at 1920×1200, 2026-12-14.

The inspector's animation section was previously called unreachable from the page:
wheel probes over `OPACITY` and `TRANSFORM` found no keyframe controls and I named
the panel "unmeasured". That reading was wrong twice over. The inspector DOES scroll
on the page, and its animation rows live at the bottom of a long column; they label
their buttons `Add at 0.00s` (one per channel: opacity, x, y, scale, rotation,
volume), not the words I searched for.

## Measured

- Select the media clip at `700,901`, then wheel `10 × 1000` over the inspector
  (`1760,500`): the column reaches the animation rows, whose short texts read
  `Add at 0.00s` six times, with `Reset`/`Apply` and `Hide next-step tips` below.
- Press the first `Add at 0.00s` (at `1858,502` then `1858,538` in two runs): the
  host applied the edit — session revision 41 → 42 — and the saved project gained
  `project.timeline.tracks[0].clips[1].settings.value.animation.opacity_basis_points
  .keyframes = [{at: 0/1, value: 10000, easing: "linear"}]` once saved.
- Save is explicit: the page's **Save Project** (Control+S) is what writes the file.
  Left alone, a browser keyframe edit stayed `dirty:true` for 50 s with the file
  untouched; the 30 s autosave is the recovery checkpoint (`POST /api/checkpoint`
  answered `{"dirty":true,"written":true}`), not a project save. Pressing Control+S
  answered `{"status":"saved"}`, revision moved, and `/api/session` reported
  `dirty:false`. Both keyframes were then undone (two Control+Z) to return the
  sample project to revision 44 with no animation.

## Still open

A page browser can add, edit and remove keyframes through the inspector, but a
person who never presses Save loses the edit when the tab closes: the recovery
checkpoint protects against a crash, not against a tidy exit. Whether the page
should save on its own — and how it would name the file — is a design decision, not
a defect to patch blind.

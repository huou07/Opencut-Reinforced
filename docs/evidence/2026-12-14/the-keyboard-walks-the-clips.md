# The keyboard walks the clips

Live host `http://127.0.0.1:8737/`, Demo project, Chromium 1920×1200, 2026-12-14.

## The gap

A clip is selected by tapping it. A browser keyboard user and a script had no
order to walk, so the page could only change the selection by hitting a pixel — the
one door on the editor that no label can open.

## What was added

`EditorTimelinePanelState.selectAdjacentClip(direction)` walks every clip whose
track page has loaded, in the timeline's own order (start time, then clip id),
skipping locked tracks; the first press with nothing selected picks the clip that
starts first, the end of the line clamps instead of wrapping, and the selection
goes through the existing `selectClipById` so the strip, inspector and viewer
follow it. `EditorShellPreviewScreen.selectAdjacentClip` forwards it and the
command palette carries **Select Next Clip** and **Select Previous Clip** beside the
other editing verbs.

## Measured on the page

- Before any clip was selected, Control+K → type `Select Next Clip` → Enter selects
  the clip that starts at zero: the strip reads
  `tiny_h264_aac.mp4 · 00:00.000 – 00:00.500`.
- A second press moves to the next clip: the strip reads
  `long720_h264_aac.mp4 · 00:00.000 – 00:05.000`, the inspector changes to its
  TRANSFORM/PLACEMENT/CROP sections, and the earlier tiny-clip fields are gone —
  the selection, not the pointer, is what moved.

## Lanes

- `apps/or_app/test/widget_test.dart` — "the keyboard walks clips in timeline order":
  two clips listed out of order on one track (`later-clip` first in the page),
  selection starts null, first press picks `earlier-clip`, second `later-clip`,
  a third clamps, and a back press returns to `earlier-clip`. Passes.
- `dart format`, `flutter analyze` clean on the three touched files.

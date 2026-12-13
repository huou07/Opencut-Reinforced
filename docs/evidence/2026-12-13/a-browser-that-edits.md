# A browser that edits

Scope: whether the staged page at `http://127.0.0.1:8737/` is an editor a person
can drive, judged by what the host reports after keystrokes in Chromium — not by
a transport lane. Measured on Debian with Playwright driving `/usr/bin/chromium`
at 1920×1200 against the live host (desktop bundle and staged web build from
HEAD `8f186c97`).

## What ran

1. The page loaded the host's project (media library, viewer, two tracks, one
   clip each), `GET /api/session` reporting revision 15 and clean.
2. Two `ArrowRight` presses moved the preview: `frame_sequence` 7 → 9 at 30 fps,
   the host's own preview state growing a generation per step.
3. `s` split the video clip: track query before `video:1`, after `video:2`, the
   project revision moving 15 → 16 and dirty turning true. `history.undo` three
   times and `/api/save` returned the fixture to one clip, revision 19, clean.

## What did not work in this pass

- **Selecting a clip by clicking its lane and pressing `Delete` did nothing.** The
  clip's semantics node reports the correct on-screen rectangle (`368,877,328,48`
  at this viewport), and clicking inside it neither changed the revision nor
  removed a clip, while the same keystroke after clicking a toolbar button
  (frame-rate menu, blade tool) does reach Flutter. The working hypothesis is that
  the pointer reaches the canvas without the timeline's selection gesture being
  recognised at these coordinates; the window's own delete lane passes on the
  Linux device, so the page's pointer path is where the next probe goes. Nothing
  here claims delete works from the page.
- Pointer drags (moving a clip, trimming an edge) were not attempted.
- The page's export dialog, import picker and transition/tracking pickers were
  covered by their own route and transport lanes; this pass did not drive those
  dialogs.

## Also measured

- `scripts/acceptance.sh` on this tree: **PASS**, 16 checks, 7 unverified
  (hosted-CI-only lanes: GPU offscreen, mixer device crate, AI providers, whisper,
  release-gate aggregate, packaging). The bounded Linux UI preflight PASSED, and
  the widget suite that had gone red (see
  `docs/evidence/2026-12-13/lanes-the-remote-surface-broke.md`) is green.

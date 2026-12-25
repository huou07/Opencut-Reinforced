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
3. Clicking the clip's own lane box (semantics reports it at `368,877,320,48`)
   selected it: the semantics tree grew 7 → 158 nodes and the inspector's fields
   appeared.
4. `Delete` on the selection raised the confirmation dialog (the semantics tree
   collapses to a single `Alert` node while it is up, and the dialog's rect is
   `704,519,512,162`). Confirming it — the lower-right button of that dialog at
   `1156,655` — deleted the clip: `video:0 audio:1`, revision 19 → 20, dirty.
5. `history.undo` and `/api/save` put the fixture back to one clip, revision 21,
   clean.
6. `s` on a selected clip split the video clip: track query before `video:1`,
   after `video:2`, revision 15 → 16. (An earlier run of this step is what left
   revision 16 behind before the delete pass.)

## What did not work in this pass

- Pointer drags (moving a clip, trimming an edge) were not attempted.
- The dialog's confirm button has no semantics label of its own while the dialog
  is up (the tree is one `Alert` node), so the click was found by probing the
  dialog's lower band; a person has the visible button, an agent needs its
  coordinates or a label. A `Semantics` label on that button would make the flow
  drivable without a grid search, and that is a real gap rather than a browser
  limit.
- The page's export dialog, import picker and transition/tracking pickers were
  covered by their own route and transport lanes; this pass did not drive those
  dialogs.

## Also measured

- `scripts/acceptance.sh` on this tree: **PASS**, 16 checks, 7 unverified
  (hosted-CI-only lanes: GPU offscreen, mixer device crate, AI providers, whisper,
  release-gate aggregate, packaging). The bounded Linux UI preflight PASSED, and
  the widget suite that had gone red (see
  `docs/evidence/2026-12-13/lanes-the-remote-surface-broke.md`) is green.

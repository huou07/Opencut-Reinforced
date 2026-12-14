# A served media row could not be clicked, and the host could not start without a person

Date: 2026-12-15. Host: Debian, Xvfb `:98`, project `/home/huou07/or-demo/demo.orproj`.

## What was wrong

**1. The browser window had no tree to act on.** The served editor painted
everything into canvases: `document.querySelectorAll('flt-semantics').length` was
`0`, `flt-glass-pane` was absent, and there was no placeholder to click. Every
"click the button at x,y" attempt was blind.

**2. A media row was one merged button.** Wrapping the whole card in a `Tooltip`
put a merging `Semantics` node over the drag handle, "Add to Timeline" and the
actions menu. A pointer click anywhere on the row hit that merged node (which has
no tap action), so the insert dialog never opened — measured by clicking x =
8…312 across the `tiny_still.tiff` row at 304 × 57, and by a full-height scan
before it.

**3. A launch with nobody at the keyboard parked on a dialog.** Killing a host
that had unsaved work leaves a recovery checkpoint. The next launch asks; with no
person to answer, the project never opens, the browser surface never starts, and
`/api/session` answers `000` while the window looks alive.

**4. A staged web bundle does not survive `flutter build linux`.** The build
replaces `bundle/data/web`, and a host resolves the bundle directory at startup.
A host launched after a rebuild served the small embedded page (`/` was 577
characters of text, no canvas) while `/api/*` worked — which reads exactly like a
broken editor.

## What changed

- `apps/or_app/lib/main.dart`: on web, `SemanticsBinding.instance.ensureSemantics()`
  at startup, so a served page carries its accessibility tree.
- `apps/or_app/lib/screens/editor_media_library.dart`: the tooltip moved inside
  `metadata()`, so the row's description and its three actions are siblings.
- `apps/or_app/lib/main.dart` + `apps/or_app/lib/shell/app_shell.dart`:
  `OR_OPEN_PROJECT=<path>` opens a named project at launch and skips the
  remembered session; `OR_RECOVERY=apply|discard` settles a checkpoint without
  asking.
- `apps/or_app/test/media_row_actions_test.dart`: at 304 px width the Add icon's
  rect lies inside the card, a tap fires its callback, and the row keeps its drag
  handle, add and menu as separate keys.

## What was measured after

- The served page reports **134 `flt-semantics` nodes**; `File`, `Edit`, `View`,
  the transport, track controls and the command palette are reachable by role and
  label. A pointer click on `Play` moved the playhead (`00:00:00:00` →
  `00:00:02:23` earlier in the day).
- A host started with `OR_OPEN_PROJECT` and `OR_RECOVERY=apply` answered
  `/api/session` 200 **52 s** after launch (the surface binds after the first
  frame).
- The panel's insert gate turned on within ~30 s of load: `insert=true
  match=true preview=true`.

## The trap beside it: a failed drill-in had no way out

The panel draws `SequenceContentsPanel` when `sequence != null || sequenceError
!= null`. The close control's handler was wired as
`onCloseSequence: _openSequence == null ? null : _closeSequenceContents`, so the
**error** state (a sequence removed in another window) rendered a panel naming
the problem with no close button at all — the page was stuck in that panel, which
is why the media library was unreachable there. The handler is now offered
whenever either field is set, and
`apps/or_app/test/sequence_drill_in_exit_test.dart` proves the error state still
shows `sequence-contents-close` and that tapping it calls the handler.

## The rebuilt bundle, both addresses, and the project switch that is not there

Measured later on 2026-12-15 against the host on `Xvfb :99` at `a6ae8c56`:

- `GET /main.dart.js` from `http://127.0.0.1:8737/` and from
  `http://10.8.0.1:8737/` (the WireGuard address) both answer 200 and both
  `sha1sum` to the built `apps/or_app/build/web/main.dart.js` and to
  `apps/or_app/build/linux/x64/release/bundle/data/web/main.dart.js`
  (`43512ac7f370…`), so the two addresses are one host serving one staged bundle.
- Both answer `/api/session` with `Demo`, `dirty:false`.
- The page cannot open or switch projects, by design: `_checkFileLifecycleAvailable`
  (`apps/or_app/lib/shell/app_shell.dart:3976`) refuses with "Projects are created
  and opened in the desktop window; this page follows the project that window has
  open", and `project.open` is not an `ApplicationRequest` variant, so
  `/api/command` cannot ask for it either. A URL parameter cannot fix this; a
  host-side lifecycle command is the missing piece.
- A Playwright click on a media row still found no target (`clicked:null`), which
  is the same open question the "Still open" section above records, not new
  information.

## Re-probed on the rebuilt bundle (03:23)

After `flutter build web --release` at `b4c09c65` and
`scripts/stage_web_bundle.sh`, the running host served `main.dart.js`
`01ee8bb2717d` (same sha as the build and the staged copy). A Playwright pass with
semantics on found **134 visible `flt-semantics` nodes and none labelled
"Add to Timeline"** (`aria-label` or text), so the row's action buttons are still
absent from the browser's semantics tree on the current bundle, not just on the
earlier one. `/tmp/page-add.png` is the screenshot; as before it is not readable
by this agent.

## The labels exist in the tree; the browser's DOM still drops two buttons (03:31)

`EditorMediaLibraryItem` now wraps its add-to-timeline `IconButton` and its
`PopupMenuButton` in `Semantics(container: true, button: true, label: …)`
(`apps/or_app/lib/screens/editor_media_library.dart`), and
`apps/or_app/test/media_row_actions_test.dart` asserts both labels are findable in
the VM semantics tree (`find.bySemanticsLabel`). The whole widget suite passed
(1 544 lanes) and the page was rebuilt and staged (`main.dart.js`
`30276a5053f1`, served sha identical).

A Playwright dump of the served page (still with semantics enabled) shows the
media row as a `role="group"` node whose label is the metadata tooltip, plus **one**
`role="button"` child at x 271 with `aria-label: null` and textContent
`"Media actions Media actions"`. The drag handle and the add-to-timeline button are
absent from the DOM. So the labels reach Flutter's semantics tree but the web
engine's DOM for this row still exposes neither of those two buttons; the fix is
in the renderer side of the row (or in how the browser build merges the row's
children), not in the widget labels.

## Still open

Pressing "Add to Timeline" in the live page was not completed. With the drill-in
exit fixed, the page reaches the media library (rows at `tiny_still.tiff`
`x=8 y=379 304×57`), but:

- the three action buttons (drag handle, Add to Timeline, actions menu) produce
  **no semantics nodes** inside the row — the row's only node is the metadata
  tooltip, `role=button`, spanning the whole card;
- clicks at x = 270…312 on the row's centre line (the painted band where the
  icons sit faintly at `x≈300`, `y≈397…403`) opened nothing.

So the row is reachable, its actions are not yet. The next probe should render
the same row on the desktop window, screenshot it at the same size and compare
whether the icons paint there — that separates "web-only paint" from "the card
still paints its actions under a merged node".

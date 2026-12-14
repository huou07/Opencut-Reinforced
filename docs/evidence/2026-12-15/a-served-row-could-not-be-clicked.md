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

## Still open

Pressing "Add to Timeline" in the live page was not completed: the media panel's
rows did not present semantics nodes in the state the page restored into (the
panel's left column drew, but no row node appeared), and the command palette's
`Show Media Panel` entry was selected by typing and Enter without the panel
appearing. The next probe should drive the panel from a known state (desktop
window first, then the same tab on the page) and read the row node's rect before
clicking.

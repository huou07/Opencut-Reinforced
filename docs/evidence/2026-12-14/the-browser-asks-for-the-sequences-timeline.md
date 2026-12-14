# The browser asks the host for the sequence's timeline

Live host `http://127.0.0.1:8737/` serving the Demo project at revision 40 with a
compound clip (`938a7c5f…`, content `{"type":"compound","sequence":"5df6e082…"}` at
`5/1` for `5/1`), Chromium at 1920×1200, 2026-12-14.

## What was broken

The picker and the placement already worked, and the strip's **Sequence contents**
button appeared once the clip was selected — but pressing it answered
"That clip does not name a sequence this window can read." The page's clip model
(`ProjectTimelineClip.sequenceId`) was null for every compound clip, because the
timeline page parser in `apps/or_app/lib/project/remote_project_gateway.dart`
(`_clip`) copied `media_id` and `source_range` and dropped `content.sequence`, the
only field that names the inner sequence. The host was sending it all along: a
direct `POST /api/query {"query_id":"timeline.clips","schema_version":2,…}` for the
video track returned both clips, the second with `content.sequence`.

## What changed

- `_clip` now reads `content.sequence` (and `content.sequence_name` when present),
  so a compound clip reaches the drill-in with its sequence id.
- The drill-in has two doors a browser can press: the selection strip button, and a
  **double tap on the clip body** (`_TimelinePointerSurface.onDoubleTap`, compound
  clips only), because a page's secondary click still does not reach the lane menu.
- `EditorShellPreviewScreen.openSelectedCompoundClip()`, reachable from the command
  palette as **Open the Selected Sequence** (Control+K, type the words, Enter), so a
  keyboard user and a script have a route that does not depend on pixel hit tests.

## Measured

- Palette route, live page: select the clip at `848,901`, Control+K, type
  `Open the Selected Sequence`, Enter ⇒ the page issued
  `project.sequence.timeline` with `{"sequence_id":"5df6e082-9cde-4525-a69e-b5780d9448fa"}`
  (captured from the browser's request body). Before the parser fix the same steps
  answered with the "does not name a sequence" message instead.
- Widget lane: "a double tap on a compound clip opens it without the menu" (1920×1200)
  and "a plain tap opens a compound clip at a desktop viewport" both pass;
  `dart format` and `flutter analyze` clean.
- Gateway lane: `remote_timeline_clips_test.dart` — "a compound clip keeps the
  sequence it draws" — passes beside the three existing cases.

## Still open

The compound clip's row is hit-testable on the page but carries no semantics node of
its own in the page's accessibility tree (a probe finds only the media row on the
same lane, while the lane label counts two clips), so a screen-reader user cannot
reach the clip by name and a script cannot find it by label. The `Sequence contents`
button and the clip's own node were observed in earlier sessions, so this is a
recurring exposure gap rather than a missing control; it is unmeasured why the node
disappears, and no pointer route depends on it.

## The panel itself, named

The panel's close control was an `IconButton` whose only word was a tooltip; a browser
exposes that as a message on an unnamed node, so the open panel could not be found by
name. It is now wrapped in `Semantics(button: true, label: 'Back to the timeline')`, and
the live page (1920×1200, the same project) finds that node after the palette route and
not before it — before the drill-in: absent; after: present at `268,140`, 40×40. The
widget lane pins it in "the drill-in names its way out for a browser".

The body controls are still not exposed on the page in the same session: after the
drill-in the tree held 22 labelled nodes, the close among them, and none of
`Add a video track`, `Add a title`, `Add a caption` or the track rows — so a nested edit
could not be pressed from the browser and remains unverified there, while the widget lane
drives `onAddTrack`/`onAskTitle` through the same callbacks.

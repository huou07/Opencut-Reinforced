# A title, typed and saved from the browser

- **Date:** 2026-12-14
- **Host:** Debian; one window; the page at `http://127.0.0.1:8737/`
- **Started from:** `#opencut-reinforced` session "Indigo Vale", project from the
  Maker's in-place store

## What was measured

The timeline's single create control (`989,812`) opened a menu whose items carried
no accessible name (ten `role=menuitem` with an empty `aria-label` and no text), so
no screen reader or driving script could choose one. Each item now states its own
label — the page reports `aria-label` "Add video track" … "Export captions (SRT)…"
after the rebuild, and `apps/or_app/test/widget_test.dart` pins six of them in
"the timeline create menu announces every item by name".

`Add title` then opened the title sheet: a `textbox` named "Title text / Enter
text" at `963,307` (350×56), duration and font-size inputs under it, font,
weight, alignment, colour, position, opacity, line height, tracking, a "Background
box" switch, and `Cancel`/`Add` at `y=943`. The textarea takes real input once it
is focused (`document.querySelector('textarea').focus()` then
`page.keyboard.insertText`), which is what a person's typing does; clicking it
through the semantics layer is intercepted by the page's own overlay.

With `Opencut Reinforced` typed and `Add` pressed, `Ctrl+S` left revision 38 on
disk and `/project/timeline/tracks[2]/clips[0]/content/text` reads
"Opencut Reinforced": a title on T1, authored and saved from a browser tab, in the
same project the window has open.

## What this does not prove

The title's pixels were not compared in the preview or in an export. The project
state is proven; the compositor drawing that text is the ordinary title pipeline
and was not separately measured here.

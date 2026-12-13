# A sequence created from the page

`http://127.0.0.1:8737/`, 2026-12-14 06:50.

The timeline's add menu (**Add a track, title, caption or marker**) now offers
"Add sequence clip…" on the page. With no sequence in the project, that opens a
**New sequence** dialog whose text input is a real `<input>` at `964,594`; typing a
name and pressing **Create** creates the sequence, and reopening the picker lists it
as **"Shot A · 0 clip(s)"** under a "Place a sequence clip" heading.

Clicking that row did not place the compound clip (the timeline's clip rows still
showed only the two media clips and no "Sequence contents" button appeared), so the
placement step is still open. What is measured: a browser can create a sequence
through the same dialog the window uses, and the picker reads it back.

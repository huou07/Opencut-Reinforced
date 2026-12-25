# Feature — Media Library and Import

Last reviewed: 2026-12-24

Scope: bringing media into a project, showing it, replacing it, and telling the
user precisely what is wrong when it cannot be used.

## Import

- Desktop: multiple selected local files and bounded recursive folders.
- Web: browser media files upload into the project's own `media/` folder through
  the resumable upload queue (progress, cancel, retry and SHA-256 verification),
  a host path can be imported, and one host folder can be imported through the
  host's bounded folder reader into the same `media.add` path.
- Android: persistable SAF tree/document grants, bounded by depth and entry
  count, with an app-private working copy.
- Each successful source enters canonical state only through `media.add`.
- Sources are probed independently: a failed item leaves project state unchanged
  while successful items remain imported, and the user gets a combined result.
- While a batch runs, the top bar reports `Importing 2 of 5 · name…` with an
  import glyph, so a slow file is visibly in flight instead of leaving the
  surface silent. A completed multi-file batch reports the count.
- A running batch can be stopped: the bar offers `cancel-import` (tooltip
  "Stop importing", key `cancel-import`) next to the line. The file already in
  flight finishes and keeps its place, nothing after it is attempted, and the
  closing line says what happened — "Imported 1 selected files, then stopped;
  1 were not added.", or "Stopped before anything was imported. N … were not
  added." with any failures still named. The flag lives in the shell and is
  reset at the start of every batch, so a stop never leaks into the next one.
  `apps/or_app/test/media_import_flow_test.dart` covers the loop and
  `apps/or_app/test/widget_test.dart` covers the button.
- Opening an existing project and importing into it is proven end to end by
  `scripts/ui_scenarios/existing-project-import.json`: the project is saved
  without a sequence frame rate (the shape a new project can be saved in), the
  real clip imports, and inserting it creates the missing track.
- Folder import accepts at most 64 supported files, does not follow desktop
  symlinks, and reports an empty or oversized selection before mutating anything.
- Unsupported media is reported as unsupported (container or codec), never as
  corruption.
- A failed packaged `ffprobe` does not block import: the bridge falls back to
  the libavformat it links for playback and applies the identical matrix. The
  `mov-import` journey imports a real QuickTime file in the running app with
  `OR_FFPROBE_PATH` pointed at a missing executable, so the fallback is the path
  under test.

Supported profile: Matroska and WebM with AV1, VP8/VP9, H.264, H.265, FFV1,
ProRes, MJPEG, MPEG-4 and similar video codecs plus AAC, Opus, Vorbis, FLAC, ALAC,
AC-3/E-AC-3 and PCM audio; MOV/MP4/M4V with H.264/H.265/AAC; WAV, MP3, Ogg, FLAC,
AIFF and AVI single-container files; PNG, JPEG, WebP, TIFF and OpenEXR stills.
GIF is converted before import rather than admitted as a native clip: the in-process
decoder preserves frame delays, disposal, loop metadata and transparency, and writes
an ordinary project-owned video (`media/<name>-gif.<ext>`) that enters the library
through the normal `media.add` path. Opaque GIFs become MP4; transparent GIFs become
lossless alpha Matroska when supported (or WebM alpha when chosen), otherwise they
are flattened onto a chosen background with the loss stated in the dialog. Output
resolution, frame rate and play count are configurable; project save writes the
converted asset as a relative `project_file` reference so reopening and moving the
project keep it portable.
Rejected
containers stay named, and a codec the *running build* cannot decode is refused at
import with `UNSUPPORTED_CODEC` rather than admitted and failing at the first
preview frame.

The codec list is the shared matrix; it is not a promise that every host decodes
every codec in it. Import opens one real decoder and decodes the first video
frame, so a codec whose decoder exists but which this machine cannot run is
refused with `DECODE_UNAVAILABLE` and the reason. Measured rows per host, the
exact command that produced them and the AV1 finding on Apple silicon are in
[reference/media-capability-matrix.md](../reference/media-capability-matrix.md).
The release bundle links the approved LGPL media-interchange build while a local
debug build may link a different, smaller set. See
[architecture/media-pipeline.md](../architecture/media-pipeline.md).

## Library surface

- Media panel lists items with metadata, thumbnails and audio waveforms.
- Search filters the library without touching project state; a search with no
  matches names the result and offers **Clear search**.
- Removing an item is a command and is guarded when timeline clips reference it.
- Relink replaces one item's source under the same `MediaId` and preserves
  timeline references; it is undoable.
- Offline/missing sources are shown as such on EVERY surface that lists an item,
  because they all ask one question: the library row draws a warning naming Relink
  Source, and `or media list` ends the line with `MISSING SOURCE: relink it to point
  at the file again`. Before that the CLI printed the same item as an ordinary line —
  format, duration, codecs — which reads as a file that will play. Loading a project
  never probes a source either way.
- A project whose folder moved is answered in one command instead of one per file:
  `or media missing --project P [--search DIR]` names every gone source with the
  files under DIR whose name matches, and `or media relink --project P --all-from
  DIR` applies it. It relinks the ONE match and leaves a name that matches twice
  alone, naming both paths — two cameras both write `clip.mp4`, and a relink to the
  wrong one changes the picture while every clip still resolves, which is a failure
  that looks like success. The walk is bounded at sixteen levels and two thousand
  entries because a person may point it at a home folder, and a walk that reaches
  that bound says the folder was not read to the end instead of reporting the file
  as absent. The matching DECISION is one function in the core
  (`match_missing_source`), so the CLI's walk and the app's folder picker cannot
  drift into relinking different files from the same candidates. Both surfaces offer
  the batch: `Relink N Missing…` appears in the media library only when something is
  actually missing, and it sends the files the folder pick has returned rather than a
  location the app re-derives. The batch re-reads the revision between files — the
  previous relink moves it — so a folder of four is four relinks, not one and three
  conflicts.
- A relink onto a file that IS a different bundled asset restates the credit, because
  the engine keeps the recorded credit when a relink says nothing (moving a file is not
  a claim that it stopped being the same asset) and only a caller that knows which entry
  the new bytes are can say so. The window asks the catalogue — by recorded length
  first, by digest only when an entry has that length — and calls the relink that states
  the id; `catalogue_entry_for_bytes` in the core is the rule (length AND digest, and
  nothing for an entry that describes no single file), so the window and the CLI cannot
  decide "the same asset" differently. Bytes that are no catalogue entry keep the
  recorded credit and the window says so instead of implying it was corrected (§73).
- The BATCH door applies the same rule, and it is the one that needs it most: matching by
  file name is exactly how a person swaps one synthesised sound for another, so a folder
  of replacements can relink all four sounds of a project to different ones. Both
  `or media relink --all-from DIR` and the window's `Relink N Missing…` read the file they
  are about to relink and restate the id the catalogue names for those bytes, because the
  credits list is what the export dialog prints for a person to paste into a description
  (§76). A replacement that is no catalogue entry keeps the recorded credit.
- A source this host cannot inspect is reported AVAILABLE rather than falsely
  missing: an Android SAF document is only checkable by asking its provider, and a
  `file:` URI this platform cannot resolve is a file this host cannot see, so it is
  missing rather than available.

## Generated previews

Thumbnails and waveforms are produced by bounded background jobs into disposable
cache storage with a persistent LRU index. They are regenerable and never part
of the project. Proxy generation exists as a cache foundation, not as an exposed
workflow.

A preview that finishes for media no timeline clip shows repaints only the media
pane, through a value listenable; media a clip shows still publishes through the
editor state so the clip filmstrip updates. The pane therefore fills in without
rebuilding the editor for every thumbnail, and the timeline keeps the only
snapshot of previews it paints.

A preview that fails leaves a retry control in its place rather than a muted
placeholder that never resolves; retrying re-queues that one item instead of
refreshing the whole library. The whole tile is the retry target, not the
sixteen-pixel glyph inside it.

A page of the library that fails says so in a footer with its own Retry, which
reloads the open project state rather than appending a second page; the footer
Retry is unavailable while a page is in flight so one press cannot queue a
duplicate request over a page that was just appended.

## Where

- `crates/or_core/src/` — media identity, probe, cache, jobs
- `crates/or_app_bridge/` — artifact service wiring
- `apps/or_app/lib/screens/editor_media_library.dart` — library pane and item rows
- `apps/or_app/lib/screens/editor_media_preview.dart` — one item's preview states
- `apps/or_app/lib/` — import, relink and artifact loading flows

## The search runs where the library is

The panel and the CLI each hold one page. So a filter in either of them can only
answer for the rows it has: with two hundred items and fifty loaded, a match on page
three is invisible to both, and no care in the panel could find it — it never receives
the rows it did not ask for. That is why the sentence `No media matches "…"` used to be
a claim about a library nobody had read.

The filter now runs in the core, before the page is cut, so a page is a page of
MATCHES and `total_count` is a count of matches. `or media list --query TEXT` exposes
it, `list_media_page` on the bridge carries it, and the panel's field sends every
keystroke — a search a person has to press Enter for is not the same control as a
filter that answers as they type. Matching is on the file name, case-insensitively,
because that is the only part every kind of source can answer for; a content URI has
no name and therefore matches nothing rather than silently missing every search.

Two consequences worth stating plainly. The filtered line reads `1 match` rather than
`1 of 2 items`, because the number beside it is the answer and not the size of the
library it was cut from. And clearing the field asks again: setting a controller's
text programmatically does not fire `onChanged`, so a clear that only emptied the field
left the previous search's page on screen.

With no search the request is byte-identical to the one this build sent before the
field existed — the core writes `query` only when there is one, so every other caller
(import indexing, relink, the preview's media scan) keeps the whole-library answer it
always had.

## A filter over part of a library says which part

The library loads fifty items at a time, and the search field filters the rows it
has loaded. So an empty result is a fact about those rows, not about the library —
and with two hundred and twelve items the old sentence "No media matches this
search." was a claim about the hundred and sixty-two it had never read.

The panel now says `No match among the 50 of 212 items loaded so far. Load more to
keep searching.` while a page remains, and only falls back to the short sentence when
everything is loaded. This is the same correction the CLI's bounded folder walk
needed: a "not found" that really means "I stopped looking" is the answer that makes
a person stop looking too.

## A colour is read from the file, not assumed

Every video file may say which colour matrix it was converted with, and most of
them say nothing. OR used to assume BT.601 for all of them, which is right for
most and wrong in a way nobody notices: a BT.709-tagged file decoded 12 counts of
red away from the colour it declares, while the same picture untagged decoded
correctly. A wrong answer that appears only on files which state what they are is
the kind that survives a test suite made of untagged fixtures.

The matrix is now read from the decoded frame and handed to the scaler, and it is
part of the scaler cache key so a session that sees a new declaration rebuilds
rather than converting with the first one it met. Two details are worth knowing:

- **Which side of the conversion the matrix belongs on depends on the output, and
  the wrong choice is a silent no-op rather than an error.** A YUV→RGB conversion
  reads only the input table, so a packed frame names the source matrix in. A
  YUV→YUV conversion reads both, so an NV12 frame names the source matrix in AND
  the limited-range BT.601 form out — because every NV12 consumer in OR inverts
  that form. Passing the same table twice, which was the first version, converts
  nothing and is byte-identical to passing no colour at all.
- **An untagged file keeps exactly the code path it had before.** A matrix this
  build cannot name falls back to the default rather than guessing, so a BT.2020
  file decodes as it did yesterday instead of as something confidently wrong.

Measured against `ffmpeg` decoding the same files: the tagged fixture matches to
one count, and the untagged and erased-matrix fixtures keep BT.601 exactly.

## A search that costs the library, not the asking

The search runs in the core over every item, so its cost is per-item work times the
number of items — the keystroke a person waits for. Measured on this host before any
change: 1 000 items 0.3 ms, 5 000 items 1.5 ms, 20 000 items 6.0 ms, 100 000 items
29 ms.

None of that was the comparison. Two things happened per item: the needle was folded
again for every one, and the file name was obtained by parsing the URI with
`Url::parse` and turning it back into a path — 225 ns an item, 22.5 ms of the
hundred-thousand figure.

Now the needle is folded once per search (`NameSearch`), and the name is read from
the URI's own text. The 100 000-item keystroke is 4.4 ms.

The fast path is a fast path, not a second rule: it declines on a percent escape, a
query, a fragment, or any scheme but `file:`, and asks the parser when it does. The
lane compares it against the parser on every shape it claims, so `two%20words.mp4`
still reads `two words.mp4`.

## The field asks once, when the word is finished

The engine searches the whole library per request, so a request per keystroke is a
walk of the whole library per keystroke. A person typing "holiday" is describing one
word, not seven searches.

The field now waits 180 ms after the last keystroke before asking. The panel keeps
narrowing the rows it already has in the meantime, so nothing looks unresponsive, and
a late answer cannot overtake a newer one — the same generation guard a refresh uses.
The timer is cancelled when the window goes away.

The field also survives an empty result now. It used to be drawn only while the page
had rows, so a search that matched nothing removed the control that had made it — with
the cursor and the rest of the word inside it. A search that finds nothing is exactly
when a person needs to correct the search.

## Loading more rows keeps the search

A page of a search is a page of MATCHES, and the engine's `nextOffset` counts
matches. The window's "Load more" asked for the next page of the whole library, so on
a filtered list it appended rows the search had excluded and dropped the matches it
had not loaded yet — a list that was neither the matches nor the library.

The shell now keeps the filter it last asked for, and "Load more" sends it. It keeps
it rather than re-reading the field, because the field belongs to the editor screen:
the surface that makes a request is the surface that has to be able to repeat it.

## Every request carries the search

A search is a property of the request, not of the panel. Three places re-read the
library — the first page, "Load more", and a refresh caused by an import, a relink or
a retry — and each of them has to carry the filter the field is currently asking with.

They did not. "Load more" asked for the next page of the whole library and appended
rows the search had excluded; a refresh read page one of the whole library and
replaced the filtered list while the search text still sat in the field, so a file the
search did not match appeared under it.

The shell now keeps the filter it last asked with and sends it on all three. It keeps
it rather than re-reading the field because the field belongs to the editor screen:
the surface that makes a request has to be able to repeat it.

A memory kept on the field's behalf has to be cleared where the field's subject
changes. Opening another project starts with no filter and no pending search: carried
across, it loaded the new project's library narrowed by the old project's word while
the field on screen was empty, which reads as a library that lost most of its files
and offers no visible cause.

Two paths install a session — opening a project, and activating a tab that is already
live — and the rule was written into the first alone. A tab switch searched the other
project with the word just left, and cleared the page without reading a new one, so
the library of a project that plainly has one was never shown again. Both paths now
clear the filter and refill what the tab shows.

## Known gaps

Representative camera-media compatibility and Android physical-device
performance. Two gaps that used to be listed here have closed: a moved folder is
now one command (`media missing` reports, `media relink --all-from` applies, and the
matching decision is one function in the core), and the bulk path was measured at
~45 ms per file on this host rather than assumed.

A five-thousand-item library was measured on 2026-11-27, and it holds up: the
project file reaches 4.2 MB, reading it takes 11 ms, writing it 4 ms, and one page of
a hundred items 18 ms in a release build. The cost of adding a source is the probe at
every library size — 59 ms at five thousand items against 50 ms at zero — so nothing
in this list grows badly with the library.

The probe used to be that ~45 ms share, because it spawned a packaged `ffprobe`.
It is now the reader the linked runtime installs, so the same file is inspected in
this process: measured on this Debian host on 2026-12-13, fifteen runs each in a
release build, `or media probe` on a one-second MP4 has a median of 4.5 ms end to
end where `or version` — the cost of starting the program and doing nothing — is
4.0 ms, so the probe itself is about half a millisecond. A spawn cannot be cheaper
than the helper's own startup, which is why the old row was what it was. The sweep
above was taken while the spawn was still the path, so its absolute numbers move
down by that share; its growth with library size is the part that still describes
the current path, because a probe does not read the library. The WINDOW was measured
next, and it does not scale either: a five-thousand-item list lays out in 367 ms
against 371 ms for two thousand, because `ListView(children:)` lays out lazily even
though it constructs its children eagerly. A lane pins that (inside a second) and
prints `MEDIA_ROW_LAYOUT`. What remains unmeasured is SCROLLING such a list, which
needs a running window rather than a widget test, and that is the honest form of the
gap now.

## Related

- [editing.md](editing.md)
- [specs/features/media-import/spec.md](../specs/features/media-import/spec.md) — the normative contract this document describes
- [architecture/media-pipeline.md](../architecture/media-pipeline.md)

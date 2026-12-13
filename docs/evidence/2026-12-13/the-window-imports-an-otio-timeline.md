# The window imports an OTIO timeline

Scope: whether a person can bring an OpenTimelineIO file into the window, and what
the two importers (the CLI verb and the window) do when a reference cannot be
placed. Measured on Debian against the working tree; not packaged acceptance.

## Why this run

OTIO export already worked end to end (see
[the browser receipt](the-browser-serves-the-window.md)); import existed only as
`or project import-otio`, so a cut could leave OR but not come back through the
UI. The bridge gained `ProjectHostHandle::import_otio`, the File menu and the
command palette gained **Import Timeline from OTIO…**, and both doors were then
measured against the same file.

## What was run

The semantic UI harness, on the scenario this slice added
(`scripts/ui_scenarios/import-otio.json`): new project → palette → *Import
Timeline from OTIO…* → the notice → the clip in the timeline → `Ctrl+S` → the
saved project file. The fixture picker answers the dialog with a one-track,
one-half-second timeline whose reference is the repository's own
`crates/or_media/tests/fixtures/tiny_h264_aac.mp4`, so the real probe and the real
`media.add` run.

```sh
export PATH="$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"
export FFMPEG_INSTALL_PREFIX="$HOME/or-build/ffmpeg-8.1.3-install"
python3 scripts/or_ui.py run scripts/ui_scenarios/import-otio.json
# RESULT: OR_UI=PASS  (report at /tmp/or-ui-import5/report.json)
```

| Step | What it proves | Result |
|---|---|---|
| 11 (`wait_label` `Imported 1 track and 1 clip`) | the bridge ran the file, added the media the reference names, and the notice reported what landed | PASS |
| 12 (`wait_label` `tiny_h264_aac\.mp4`) | the clip is drawn on the timeline with its media's own name | PASS |
| 15 (`expect_file_json` `project.timeline.tracks.0.clips.0.content.type` = `media`) | `Ctrl+S` wrote the imported clip into the project file | PASS |

Screenshots: `shot-palette-import-timeline-9.png` (the palette item),
`shot-imported-timeline-13.png` (the clip after the import).

The bridge lane (`crates/or_app_bridge/tests/otio_import.rs`, five tests) holds
the contract without the harness:

| Test | Result |
|---|---|
| a timeline is imported with the media it names — one file named twice yields one library item, two clips, the gap stays a hole | PASS |
| a reference this host cannot find is named and skipped — and the track it would have lived on is not created empty | PASS |
| a clip that cannot play on its track is named and no empty track is built | PASS |
| a file that is not JSON is refused by the import door | PASS |
| a path that does not exist is refused before anything is added | PASS |

## The defect the first run found

The first scenario used a WAV on a `Video` track. The import added the media, added
the track, and then the clip was refused with
`TIMELINE_MEDIA_INCOMPATIBLE` / "media has no stream compatible with the timeline
track" — leaving a half-built timeline behind. The CLI had the same shape: it
would have saved a project with a track its clip could not live on.

Both doors now classify every clip against the track it was given **before any
command runs** (a new `mismatched` list, next to `unresolved`), and a track whose
clips are all skipped is not created. Measured through the CLI on a scratch
project:

```
$ or project import-otio --file p.orproj --from in.otio --json   # wav on a Video track
{
  "clips": 0,
  "mismatched": ["file:///tmp/otio-audio2/fixture.wav"],
  "skipped": 1,
  "tracks": 0,
  "unresolved": []
}
```

and the human report: `Added 0 clips on 0 tracks from in.otio. 1 clip was skipped.
1 clip names a file that cannot play on its track: file:///tmp/otio-audio2/fixture.wav.`

## What this does not establish

- Import runs only in the window. The page keeps export and refuses import with a
  sentence: a browser has no host path to hand the importer.
- The other scenario files were not run in this pass. `flutter test` on
  `test/widget_test.dart` reports the same 18 `!timersPending` failures with and
  without this slice (measured by stashing the tree and re-running), so they are
  older than it, not caused by it.
- No speed claim: the import runs the same probe and commands the media picker
  runs.

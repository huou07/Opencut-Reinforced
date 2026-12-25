# A browser export, from the sheet to a downloaded file

Date: 2026-12-14. Host: the Debian development host. Project:
`/home/huou07/or-demo/demo.orproj` (one 5 s clip). Page:
`http://127.0.0.1:8737/`.

The whole browser export loop ran in one session:

```
page       select the clip → Control+E opens the sheet (726,294 468×613)
click      Continue (1082,851 88×32)
POST       /api/export/start → 200 {"succeeded":true,"message":"Export queued.", "job":{…}}
POST       /api/export/status → job.state "succeeded"
receipt    "Exported Demo.mp4" — "This delivery is already this render byte for
           byte, so nothing was encoded again."
click      the receipt's action (68×18 at the snackbar's left edge)
download   Demo.mp4 — 6,576,755 bytes, ffprobe duration 5.013 s
```

Two findings came out of it. The reuse is real and correct: the sheet offered the
delivery the project already carried, the host said so in words, and no second
encode ran. And the page names a node by its text content, not by `aria-label`:
the receipt's action was a `button` with `aria-label: null` whose words ("Download")
were its children, and the sheet's rows behave the same way. `OrSnackBar` now also
states the action's label explicitly and
`apps/or_app/test/widget_test.dart`'s "a snackbar action announces its own label"
holds the node's label, so a reader that only reads labels still names the action.

The one blind step left is which preset row in the sheet selects which profile;
the run above used the sheet's defaults (H.264, the sheet's own resolution), and
driveability of the profile rows is still unmeasured.

## The same sheet, a different profile

The sheet's rows are named by their text content. Chosen by name — "Smaller file"
(WebM 1080p) at `960,450` — and Continue at `1126,867` (unchanged after the
profile change), the host wrote `Demo.webm` beside the project at 03:12:
VP9 1920×1080 + Opus, 5.008 s, 1,546,450 bytes, its delivery receipt
(`Demo.webm.delivery.json`) naming `webm_vp9_opus`, quality `speed`, encoder
`libvpx-vp9`. So the browser drives a non-default profile through the same sheet
and the same export path; the default H.264 run above and this one share the
code path.

## Audio only, through the same sheet

Choosing "Audio only" (WAV) — its row moved to `960,590` once the sheet selected
it, Continue stayed at `1126,867` — wrote `Demo.wav` beside the project
(2026-12-14 03:19): `pcm_s16le`, 48 kHz stereo, 16-bit, 5.000 s, 960,078 bytes,
`volumedetect` mean −23.0 dB / max −14.6 dB, so the mix carries the timeline's
sound rather than silence. No `.delivery.json` accompanies a stem, and this run
did not see the receipt's Download action before it expired: the file is the hậu
quả that proves the export, and the download route itself was verified on the
MP4 delivery.

## Lossless Matroska through the same sheet

"Keep every pixel" (Matroska lossless) — row `960,538`, Continue moved to
`1126,945` once the row was chosen (the dialog grows with the selected profile,
so the footer must be found again rather than reused) — wrote `Demo.mkv` beside
the project: `ffv1` 1280×720 + `pcm_s16le`, 5.000 s, 22,050,438 bytes, the
delivery receipt naming `matroska_ffv1_pcm_s16le`, quality `quality`, 30/1. So
FFV1/PCM through Matroska is drivable from the browser and lands where the
project lives.

## Advanced rows, and a PNG sequence

"Advanced settings" (`824,723`) turns the profile rows into explicit container and
codec rows at 1920×1200 — `y=563` MP4 video (H.264+AAC), `607` WebM video,
`651` Matroska lossless, `695` WAV audio, `739` PNG sequence, `811` Quality,
`855` Faster, `921` the resolution chip (`1080p`), `1092` Cancel/Continue — and
the toggle's own row becomes "Hide advanced settings" (`841,497`).

Choosing "PNG sequence" there wrote `Demo-frames/` beside the project: 150 frames
(`frame_000001.png` … `frame_000150.png`, 94 MB), each PNG 1920×1080, plus
`Demo-frames.plan.json` with `frame_count: 150`, `30/1`, `revision: 32` and the
clip list. 150 frames at 30 fps is the project's 5.000 s exactly, so the folder
is a complete image sequence rather than a prefix.

## The File menu, and an OTIO round trip (one way)

Opening `File` (`34,20`) on the page lists the window's own items, found by name
at 1920×1200: `68` New Project… Meta+N, `108` Open Project… Meta+O, `149` Save
Meta+S, `189` Import Media… Meta+I, `229` Import Folder… Meta+Shift+I, `269`
Import Timeline from OTIO…, `309` Export Video… Meta+E, `349` Export Timeline as
OTIO…, `390` Close Project. The same click also revealed rail tools that had been
out of the earlier listing: `Illustration video (MotionScene)`, `Scopes`, and
`Levels`.

"Export Timeline as OTIO…" downloaded `Demo.otio` (3,669 bytes): an OTIO
`Timeline` named Demo with a `Stack` of two `Track`s — V1 carrying
`long720_h264_aac.mp4` with a 150-frame `source_range` at 30 fps, A1 carrying
`tiny_h264_aac.mp4` with 15 frames. So the browser's OTIO export writes the same
timeline the desktop does, with the clip names and frame counts intact.

The other direction is refused on purpose and says so: clicking "Import Timeline
from OTIO…" raises a full-width notice at `y=115`, "Importing a timeline needs a
file picker on the machine that owns the project; this page follows the project
the desktop window has open." The session stayed on Demo with `dirty: false`
(app_shell.dart:8182 takes the `kIsWeb` branch and shows that message), so the
page has no silent dead item here: it explains which machine holds the picker.

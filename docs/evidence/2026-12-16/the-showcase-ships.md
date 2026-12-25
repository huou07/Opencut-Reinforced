# The showcase ships: one OR project, two delivered renders

Date: 2026-12-16. Host: the Debian development host. Code: `776412b5`.
Source project: `/home/huou07/or-demo/showcase.orproj`, saved at revision 169.

The showcase is an editable OpenCut Reinforced project, not a flattened clip:
the project holds nine rendered scene clips, a 22-line narration track, a
music track built around the narration, a 41-cue caption track, a title clip
with keyframes and five sound-effect clips, and it exports a 74-second film
from both the desktop host and the browser. The desktop master and the export
produced through the page have independent hashes and both decode clean.

## Deliverables

| File | Bytes | SHA-256 | Probe |
|---|---:|---|---|
| `/home/huou07/or-demo/OpenCut-Reinforced-Showcase.mp4` (desktop master) | 28,667,646 | `6f777b2598dc4a5928bd04fe677345f0914ea915c4dfed9ef129838041e193a5` | H.264, yuv420p, 1920×1080, 30/1, 2,220 frames; AAC stereo 48 kHz, 3,470 frames; 74.005 s; 3,098,995 b/s |
| `/home/huou07/or-demo/OpenCut Reinforced Showcase.mp4` (Web Export sheet) | 30,130,461 | `2fffd3680527f33514d5b8fb4d6db0d969b72f2d78e5b0cb12a1c4f3c352e153` | H.264, yuv420p, 1920×1080, 30/1, 2,220 frames; AAC stereo 48 kHz, 3,470 frames; 74.005 s; 3,257,127 b/s |

`ffmpeg -v error -i FILE -f null -` returned exit 0 with no error lines for
both files. Both files measure −16.5 LUFS integrated, −2.0 dBFS true peak and 1.7 LU
LRA by `ebur128`; both also decode clean. The Web file's receipt sidecar matches the open
showcase project (digest
`3c12b84968f9014f94988f6b611ec5a520cfab5851da8a994eef10af2e53929d`, 123 clips,
no differences).

`or project audit --file /home/huou07/or-demo/showcase.orproj` exits 0 and
prints `123 clip(s) resolve to 3c12b84968f9014f94988f6b611ec5a520cfab5851da8a994eef10af2e53929d`.
The project remains editable: the final browser smoke and Web Export showed the
same six tracks and 123 clips, and reopening the project from recents after a
reload reached the same file.

## The project

| Part | Content |
|---|---|
| Timing | 74.0 s, 30 fps, 1920×1080, nine beats; 2,220 frames |
| Video | 9 scene clips rendered by the workspace pipeline through OR's MotionScene renderer, including the film's scene compositions |
| Narration | 22 lines, 38.33 s of speech after the 1.6× tempo; one audio track, 22 clips; the manifest carries 44 cue rows, while the project carries the proofread 41 captions |
| Music | one audio track, 45 source segments after narration-window ducking (the first and last clip carry the fades) |
| Captions | 41 proofread cues from the 44-row narration manifest, in a caption track; style bottom, 26 pt, −420 basis points, bundled Inter |
| Title | one text clip at 59.4 s, 6.6 s, top anchor, 27 pt bold, `#E8E2D4`, keyframed opacity, x and y (x −35→0 canvas units, y +12→0 in the first 0.6 s, opacity 0→10,000→10,000→0 basis points through 0.0/0.4/6.1/6.6 s) |
| Sound effects | 5 clips on their own audio track: whooshes at 21.4, 38.3, 58.3 and 66.3 s (−9 dB) and an impact at 67.0 s (−8 dB); rendered through OR's asset renderer |
| Transitions | fade-through-black, 0.3 s, out of the fx clip and into the second editor clip; a 320-unit edge softness on the fx clip |
| Audio | narration + music + sound effects; master gain +3.8 dB with limiter; final programme −16.5 LUFS / −2.0 dBFS |

The film covers the introduction, the shared Rust core, the desktop window,
the Web page, the Assistant, the MotionScene composer, local speech and Whisper,
the timeline assembly, and the closing call to action. The title words
`MỘT PROJECT · HAI GIAO DIỆN` are visible at 61.5 s (OCR placed them at y 28–79,
above the editor chrome at y 118). Caption OCR samples at 0.633 s, 6.0 s,
10.0 s and 41.0 s returned the expected narration lines.

## How it was made (and with what)

The project was edited and exported by OR's own core and bundling/CLI path:
`or timeline add-track/insert-clip/insert-text/set-text/add-keyframe`,
`or timeline import-captions`, `or assets render`, `or motion publish` for the
scene clips, and the host export path. The narration was synthesised with the
VieNeu-TTS v3.8.7 local server (voice Ngọc Huyền, ONNX CPU) that is the engine
behind the app's local TTS manager; the script was normalised to 1.6× and placed
by the OR agent-workspace video pipeline (`tools/` and
`templates/video-pipeline` under `~/.local/share/io.github.huou07.or_app`).
The 22 lines were reviewed, the music bed was produced by the workspace sound
helper, and the caption text was proofread from the Whisper large-v3-turbo-q5
transcript and re-timed from the measured line lengths. The narration was then
imported through OR's timeline verbs, not pasted as a prebuilt film.

This is deliberately not a claim that every component came through the browser:
at this revision the Web TTS dialog offered host system voices only; later same-day
work adds installed local-engine voices (`e2582901`), host engine controls
(`452aa3b1`), browser voice enrolment (`2f6065e7`) and browser recording
(`a980e0f6`); see [the local-voice receipt](./the-local-voice-reaches-the-page.md),
[the local-engine receipt](./the-host-owns-the-local-engine.md),
[the voice-enrolment receipt](./the-page-enrols-a-voice.md) and
[the recording receipt](./the-page-records-a-take.md). Generated music has its own
page path and is recorded there. The film's edit and its two exports are OR's; the
local speech engine and sound helper are inputs generated with the local workspace
toolchain.

## Verification retained

- Independent `ffprobe` for both files and full sequential decode above.
- The host export's receipt (shown in the browser receipt run) recorded the
  mastered Web export; the desktop master predates that run and is the file
  that the desktop window exported after the final effects were added.
- `or project audit` resolves every clip and prints the project digest.
- The page's final smoke saw the six-track / 123-clip timeline; the Web export
  wrote the file and the receipt matched.
- ASR of the final mix returned 22 segments over the 22 lines; 21 line starts
  agreed with the measured placement within −0.14 s to +0.06 s. One segment
  started at 30.0 s instead of the measured 31.5 s (the model extended across
  the motion beat boundary). That is an ASR boundary effect recorded here;
  the placed audio and captions use the measured line times.
- Live loudness, peak and LRA, and the pre-master reference at
  `/home/huou07/or-demo/diagnostics/OpenCut-Reinforced-Showcase-pre-master.mp4`,
  are retained in the working evidence logs.

## Limits

- Visual checks were OCR and sampled stills, not a frame-by-frame human
  review; audio checks were the measured probe, loudness/peak and ASR, not a
  human listening panel.
- The 74 s cut was retimed from an initial 90 s plan to the nine-beat scene
  library; the shortened cut is what is delivered. The 90 s working files are
  not part of this deliverable.
- The full UI and export runs were made on one Debian host under Xvfb; no
  macOS or Windows verification is claimed.
- `scripts/acceptance.sh` passed at `776412b5` with seven UNVERIFIED hosted-CI/owner lanes; the first run at `2b885f3d` failed only Dart formatting.
- At publication local/cloud TTS, recording and PNG-sequence export were outside the
  Web surface, and the Assistant's model picker was not driven through the panel.
  Later same-day receipts cover local voices, host engine controls, browser
  enrolment, browser recording (`a980e0f6`, see
  [the recording receipt](./the-page-records-a-take.md)) and model-picker selection;
  PNG-sequence ZIP download was verified on 2026-12-17 (see
  [the sequence receipt](../2026-12-17/the-page-downloads-a-sequence.md)). Cloud TTS
  remains outside and is recorded as a gap, not a pass. Generated music was verified
  on the page in the browser receipt.

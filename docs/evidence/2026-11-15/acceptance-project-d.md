# Acceptance project D — code to video, and what "editable" honestly means here

Date: 2026-11-15. Revision `db43b864`.
Scripts: `scripts/acceptance_code_video.sh` + `_measure.sh` + `_check.py`.

## What the project contains

Four artifacts, each authored as **code** and brought into a 1280×720 / 30 fps
timeline:

| Source | Path here | Result |
|---|---|---|
| `scene.rs` (Rust) | `or motion from-code` → `.ormotion.json` → `or motion render` → PNG | 27 typed nodes, a 67 567-byte still |
| `figure.py` (Python) | same, tokenised as Python rather than plain text | 26 nodes, 62 342 bytes |
| `notes.txt` | same, plain text | 18 nodes, 65 140 bytes |
| `badge.json` (Lottie) | `or tools start lottie --input` → the companion renders an MP4 | 4 664 bytes, exit 0 |

All four then enter the project as **ordinary media**, are placed on a video
track, and take the editing verbs any other clip takes — `set-clip-visual`
`--scale 800 --vignette 1500` and `--transition-in cross_dissolve:1/4` on the
first scene.

## The honest classification of the import mode

The mission names three ways to bring code output in — **native editable**,
**linked composition**, **rendered media** — and is explicit that an MP4 must not
be advertised as an editable project. What this build has is:

- **rendered media for the companion renders** (Lottie, glTF, ffmpeg): the file is
  a video, and the record beside it (`<file>.orprovenance.json`, written by
  `or tools provenance write`) carries the tool, its version, the exact argument
  vector and the source manifest. Re-rendering is a re-run of that command, which
  the record makes reproducible.
- **native editable for the scene path**: `or motion from-code` produces a
  **MotionScene**, not a video — a typed document OR parses, validates, inspects,
  and can edit through typed operations. Its still render is what enters the
  timeline as an image here, and the scene itself is the editable artifact.

That second point is the one worth stating precisely, because it is the difference
between "code to video" and "code to a picture of video": the scene **is** editable
content in OR, and a rendered clip from it is one of its outputs.

## What is measured

```
   scene: 27 nodes, still 67567 bytes
   figure: 26 nodes, still 62342 bytes
   notes: 18 nodes, still 65140 bytes
   media items: 4
   provenance records: 1
   first clip: scale 800, vignette True, transition cross_dissolve
   scene brightness: 18.8 28.3 28.6
RESULT: four code sources became scenes OR drew, entered the timeline, and still
take editing verbs
```

The brightness line is the sequence's own evidence that three different scenes
exported as three different pictures rather than one repeated still.

## Proven able to fail

Resetting the first clip's transform and effects:

```
FAIL: the rendered clip did not take the editing verbs
RESULT: 1 code-to-video claim(s) failed
```

## Two mistakes this page made

1. **`or tools run lottie -- badge.json out.mp4` is not the documented form.** It
   passes a bare command line, so `node` was handed the JSON file as its script and
   Node answered `ERR_IMPORT_ATTRIBUTE_MISSING`. The job form is
   `tools start <id> --input FILE`, which fills `{script}` and `{output}` from the
   catalog. The CLI's own `--help` line says `start <id> [--input PATH]`; the
   first version of this script ignored it.
2. **The render is a background job.** The first run copied a 4 664-byte file that
   was still being written and then reported "lottie output: absent" on a later
   run. The builder now waits on `tools status` until `running` is false.

## Where it runs

| Host | Composition | Lottie companion | Result |
|---|---|---|---|
| macOS M5 | 4 media items, 1 provenance record | ready | PASS |
| Debian i5-13500T | 3 media items, scene path only | **missing** | PASS, and says so |
| Windows Core 5 120U | not run — host unreachable | | |

Debian's renderer is installed per project and needs a browser, so it takes the
scene path only. The first version reported that as a product defect ("the rendered
clip carries no provenance record"); the check now reads the companion's state,
takes the render path when it is ready, and states which path ran. A host limit is
not a defect, and it must not be able to look like one.

## Limits

- **No engine adapters.** Manim, Motion Canvas, Remotion, Blender, Bevy, D3 and
  the rest are not integrated; there is no manifest, no preflight and no linked
  re-render. This project proves the *scene* path and the *companion render* path,
  which is what exists.
- **No linked composition.** Re-rendering is a manual re-run; nothing tracks that a
  clip came from a source file that has since changed.
- The scene path takes a **file**, not an expression in a language with a runtime:
  `from-code` tokenises and lays out source text into a typed scene, which is a
  different capability from executing it. Named here so the row in the matrix can
  stay PARTIAL with a reason.

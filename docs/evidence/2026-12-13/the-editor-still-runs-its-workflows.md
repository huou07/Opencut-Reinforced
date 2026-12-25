# The editor still runs its workflows

Scope: whether the window's own editing workflows still work on this tree, after
the post-0.1.29 shell churn. Measured on Debian against a debug build the harness
built from the working tree; not packaged acceptance.

## Why this run

0.1.29 is the published line, and this tree is 331 commits past its tag. The
question was not "does it compile" but "does a person still get the workflow":
open a project, cut, keyframe, animate, mix, move a cut out. The repository's own
instrument for that is the semantic UI harness (`scripts/or_ui.py`, 188 scenario
files), so it was pointed at the build instead of trusting unit lanes.

Environment (the first attempt failed without the second line; the app could not
load its bridge, not the scenario):

```sh
export PATH="$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"
export FFMPEG_INSTALL_PREFIX="$HOME/or-build/ffmpeg-8.1.3-install"
python3 scripts/or_ui.py run scripts/ui_scenarios/<name>.json
```

| Scenario | What it drives | Result |
|---|---|---|
| `editor-journey` | home → projects → new project → import → split → export dialog → cancel (53 steps) | PASS |
| `keyframes` | keyframe add/edit on a clip's transform | PASS |
| `curve-editor` | the Bezier curve editor over an animation | PASS |
| `audio-eq` | track EQ and compressor on, adjusted, off | PASS |
| `motion-scene-edit` | a MotionScene edited and rendered | PASS |
| `transition-gui` | a transition inserted and adjusted from the timeline | PASS |
| `export-otio` (new, `/tmp/or-ui-scenarios/export-otio.json`) | new project → palette → `Export Timeline as OTIO…` → `Exported` notice, file on disk | PASS |

## A lane measured against a moving tree is not a verdict

The first batch of four (`audio-eq`, `curve-editor`, `motion-scene-edit`,
`transition-gui`) ran **while** the tree was being edited for the OTIO slice, and
all four reported FAIL. One log even shows a warning from the in-progress
`or_web` source, and another died in `rustup` between two edits. Re-run on the
committed tree, all four passed. Nothing was fixed for them; the failures were
the build, not the product — the same lesson the harness already records for the
negative control (a run that never reached a step is the host's failure, not the
control's). Run a lane against a commit, not against a working directory.

## Second pass, same day: the capabilities the first pass did not cover

After the OTIO-import slice landed (`986281ba`), thirteen more scenarios were run
on the committed tree, chosen to cover the capability list rather than the
editor's frame: masks, chroma key, blend modes, grading, LUTs, text, captions,
audio automation, the track mixer, speed, freeze, a ripple trim and a compound
sequence's drill-in.

| Scenario | What it drives | Result |
|---|---|---|
| `mask-shape` | a shape mask drawn and adjusted | PASS |
| `chroma-key` | a key set from the inspector | PASS |
| `blend-mode` | the blend picker applied to a clip | PASS |
| `colour-grading` | the grading controls | PASS |
| `lut-look` | a look table loaded and applied | PASS |
| `text-journey` | a title added, styled and kept on save | PASS |
| `caption-import` | a SubRip file through the review dialog | PASS |
| `audio-automation` | gain automation keyframes | PASS |
| `track-mixer` | the mixer's faders | PASS |
| `clip-speed` | speed changed on a clip | PASS |
| `clip-freeze` | a clip frozen | PASS |
| `ripple-trim` | a ripple trim on the timeline | PASS |
| `compact-sequence-drill-in` | a compound sequence opened, edited and left | PASS |

(The sweep also listed a `sequence-drill-in` name that does not exist — the file
is `compact-sequence-drill-in.json` — and the harness refused it as an unknown
scenario, which is the right answer to a name nobody wrote.)

That is twenty scenarios on this tree, and it covers every workflow the
capability list names at the level the harness can drive: drawing a mask,
keying, grading, a title, a caption file, a mix, a speed change, a freeze and a
nested sequence all reach the engine through the window's own controls.

## What this does not establish

- The other ~168 scenarios were not run. A passing set of twenty is not a green
  suite; it is a claim that these twenty workflows still work.
- No packaging, no other host. `editor-journey` at `0.1.29` was a macOS journey
  with its own fixtures; the workflows are the same, the pixels are not.
- `motion-scene-edit` and `transition-gui` pass with software rendering under
  Xvfb; that is behavioural evidence, not a GPU performance claim.

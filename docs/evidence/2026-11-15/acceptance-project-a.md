# Acceptance project A — professional compositing, measured on its own pixels

Date: 2026-11-15. Revision before this round: `b52d1ef9`.
Script: `scripts/acceptance_compositing.sh` (builds the project, exports it twice)
and `scripts/acceptance_compositing.py` (asserts the composite).

## What the project contains

Four 4 s video sources with a moving block each, six flat stills, one title, on
five tracks of a 1920×1080 / 30 fps sequence:

| Layer | Content | What it exercises |
|---|---|---|
| V1 | src0 0–4 s, src1 4–8 s, cross dissolve entering the second | a same-track transition between two clips |
| V2 | src2, 35 % scale, offset +300/−250 (milli-canvas) | picture in picture, transform |
| V3 | src3, multiply blend at 60 % opacity, temperature +25 % | blend against the real backdrop, colour temperature |
| V4 | six stills, 1 s each, 25 % scale, ellipse mask, 12 % feather, 70 % opacity | mask geometry, feather, opacity |
| T1 | "ACCEPTANCE A", 96 pt, white, 5 s | text over a composite |

Built entirely through the CLI verbs a person or an agent would use — `project
create`, `timeline set-frame-rate`, `timeline set-canvas`, `media add`,
`timeline add-track`, `timeline insert-clip`, `timeline insert-text`,
`timeline set-clip-visual`, `timeline set-text` — so a product defect shows up
here rather than in a hand-edited fixture.

## What it proves

The script exports the same project **twice**: once as MP4 (the RGBA readback,
which is what a video encoder wants) and once as FFV1 Matroska (the NV12
readback, which takes the planes the compositor produced). A compositor that
composited only on one of them would pass every single-layout test in the tree.

Six samples, and the two layouts agree within 6 8-bit steps everywhere:

| Sample | 0.2 s / 2.0 s / 5.0 s | MP4 | MKV |
|---|---|---|---|
| base below the stack | 0.2 s, (960,1000) | (25, 38, 144) | (26, 38, 144) |
| picture in picture | 0.2 s, (1248,300) | (25, 75, 48) | (26, 76, 48) |
| outside the picture in picture | 0.2 s, (60,60) | (25, 38, 144) | (26, 38, 144) |
| masked still centre | 2.0 s, (960,540) | (146, 176, 140) | (147, 177, 140) |
| outside the masked still | 2.0 s, (60,60) | (25, 38, 144) | (26, 38, 144) |
| second scene after the cut | 5.0 s, (960,1000) | (153, 23, 26) | (154, 23, 25) |

Beyond agreement, the script asserts what the picture has to be:

- the picture-in-picture exists **and** does not escape its rectangle (the layer
  reads (25, 75, 48), the frame beside it reads the base colour);
- the masked still changes the picture under it (the centre is nothing like the
  base);
- the second scene is not the first scene's colour (a transition that never cut,
  or a clip that never played, shows up as equal colours).

## Animation is measured on a project where the animated layer is the only ink

The composite cannot answer "did this layer move": the base video fills the frame,
so the frame's ink centre is the frame's centre, and the first attempt at this claim
read `958.0 / 958.0 / 958.0` and failed for the right reason.

The script builds a second, minimal project — one keyframed still, 300 % scale,
travelling from −400 to +400 milli-canvas over three seconds on a 640×360 canvas —
and measures the ink centre at five times:

| Time | Ink centre x |
|---|---|
| 0.15 s | 125.6 |
| 0.50 s | 180.6 |
| 0.85 s | 242.6 |
| 1.50 s | 350.9 |
| 2.85 s | 538.5 |

Monotonic, and **413 px** of travel against the 256 px the keyframes ask for as a
floor (`0.8 × 320`); the ink's own width explains the rest. **Proven red** by
returning the static transform from `animated_settings`: every sample reads 350.9
and the run reports `the keyframed layer did not travel monotonically` plus `the
travel is far short of the keyframes`.

## Save/reopen must not change the project

The script opens the project through a real session, writes every clip's visual
state back as it stands, saves, and compares the document before and after —
ignoring only the revision the write itself advances. A field the wire format
drops (a mask, a blend mode, an effect order) is present before and absent after.

Proven able to fail by injecting `visual.mask = None;` into every visual write in
`crates/or_cli/src/commands.rs`: the run reports
`FAIL: save/reopen changed timeline` and `RESULT: 1 composite claim(s) failed`.

Two drafts of this check were vacuous before that:

1. Comparing pixels of the original export against a re-export after a save. The
   save rewrote the same file, so both exports read the same bytes.
2. Comparing `project.read_text()` before and after — same reason: the second read
   happens after the rewrite. The check now snapshots the document to a separate
   file before touching the session.

## Proven able to fail

The negative control is the cheapest honest step in this page: point the
picture-in-picture sample at a pixel outside the layer and the gate says so —

```
FAIL: the picture-in-picture layer is not visible (both read (25, 38, 144))
RESULT: 1 composite claim(s) failed
```

## Two mistakes this round made, recorded because both are easy to repeat

1. **The CLI's visual units are the model's, not percents.** `--scale 35` is
   0.35 % of the canvas, not 35 %. The first project laid a 640×360 source out at
   3.5 % and the export looked like a compositing defect: the picture-in-picture
   was a 130×74 smudge. `--scale 350` is 35 %. The help text says "the model's
   own units (milli-canvas, milli-degrees, basis points, millidecibels)" — the
   *first* wrong reading was mine, not the product's. This is a real usability
   wart (see Limits) but it was not a rendering bug.
2. **The exporter's scratch directory is shared and each run clears it.** The
   first version of the script exported MP4, then MKV, and then tried to read the
   MP4 — which the second export had already deleted. The script now moves each
   output beside the project before exporting the next layout.

## Where it runs

| Host | Composite claims | Animation claim | Round trip |
|---|---|---|---|
| macOS M5 | PASS | 125.6 / 180.6 / 242.6 / 350.9 / 538.5 | PASS |
| Debian i5-13500T | PASS | identical five numbers | PASS |
| Windows Core 5 120U | **not run** — host unreachable | | |

The Debian numbers matching macOS to the tenth of a pixel is the useful part: the
composite and the sampler agree across two GPUs and two FFmpeg builds.

## Limits

- `--scale`/`--x`/`--y` take milli-units while the inspector's fields take
  percent. Both are truthful; having two spellings for one quantity is a real
  inconsistency, and it is the next CLI/UI polish item rather than something this
  page fixes.
- The project has no audio, so A/V sync is not part of this page (see acceptance
  project C).
- The samples are single pixels on flat colours, which is what makes the claims
  legible; they do not measure gradients, feather smoothness or blend falloff —
  those have their own lanes in `crates/or_render/tests/`.

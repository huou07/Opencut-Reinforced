# Nine journeys, one at a time, on an idle host

Date: 2026-11-15. Revision `91bf4820`. macOS M5, debug app, 1440×900.

Every journey this round added or changed, run serially (a parallel sweep with a
build or a benchmark produced eight false FAILs on 2026-11-14, which is why this
list has one process at a time and nothing else running):

| Journey | Steps | Result |
|---|---|---|
| `blend-mode` | 26 | PASS |
| `mask-shape` | 26 | PASS |
| `chroma-key` | 29 | PASS |
| `colour-grading` | 34 | PASS |
| `transition-picker` | 30 | PASS |
| `effect-bypass` | 31 | PASS |
| `track-mixer` | 33 | PASS |
| `audio-eq` | 34 | PASS |
| `effect-stack-order` | 41 | PASS |

Nine of nine. Reports under `/tmp/sw-new/<name>/`.

## What this does and does not prove

It proves each river of the round reaches the product through the GUI: the panel
shows the control, the control writes the value, the project keeps it, and — for
`audio-eq` and `effect-stack-order` — the saved file carries it.

It does **not** prove the picture. `blend-mode`, `mask-shape`, `chroma-key` and
`colour-grading` assert the saved settings and the absence of an error; the pixels
are asserted by the renderer lanes (`blend_modes.rs`, `masks.rs`,
`chroma_key.rs`, `effect_golden_frames.rs`) and by acceptance project A, which
exports and samples a real composite in both output layouts.

## Platform coverage

macOS: all nine. Debian: `chroma-key`, `effect-stack-order`, `audio-eq`,
`colour-grading`, `transition-picker`, `effect-bypass`, `track-mixer`. Windows:
`blend-mode`, `colour-grading`, `transition-picker`, `effect-bypass`,
`track-mixer` were never run — the host's Task Scheduler stopped starting tasks
and then the host went unreachable, so those are **UNVERIFIED in the Windows GUI**
rather than passed.

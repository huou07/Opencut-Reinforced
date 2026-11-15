# Round: the three compositing primitives, and what they cost

Date: 2026-11-15. Base revision `7183651c`, head `af66d904`. Hosts: macOS M5
(all measurements), Debian i5-13500T (Rust + Flutter + journey), Windows Core 5
120U (Rust + Flutter).

## Why this round exists

The capability matrix classified multi-layer compositing as the mission's
foundational gap. The tree had one compositor that could move, scale, rotate,
crop and fade a layer — and nothing that decided *how* two layers combine, *where*
one exists, or *which colour* survives. Every other compositing feature the
mission names (adjustment layers, split screen, matte work, stylised looks) is
built from those three decisions, so they came first.

## What shipped

| Primitive | State | How a person reaches it |
|---|---|---|
| Blend modes (10) | `VisualSettings::blend` | Inspector chip row, `--blend` |
| Masks (rectangle, ellipse) | `VisualSettings::mask` | Inspector MASK row, `--mask*` |
| Chroma key + spill | `VisualSettings::chroma_key` | Inspector CHROMA KEY row, `--key-*` |

All three default to "absent" and are omitted from the file, so every project
written before this round opens and composites byte-identically.

## The defect class this round kept finding

Each primitive was plumbed correctly into the model, the CLI and the inspector,
and each one then **did nothing in an export**. The cause was the same every
time: `clip_covers_output` and `layer_wants_planes` are shortcuts that hand back a
decoded frame untouched, and a shortcut cannot carry a compositing decision.

- Blend mode over an NV12 layer: `multiply` moved a 128-step luma frame by 4
  steps instead of 48.
- Mask on a covering clip: the exported frame was the full source; the mask
  applied nowhere.
- Key on a covering clip: the same.

Each is now refused by `clip_covers_output`, and `layer_wants_planes` decodes a
blended layer as RGBA because the NV12 shader has no backdrop binding. Three
tests pin those refusals, and each also pins that the *identity* value of the
feature keeps the fast path, so the fix cannot cost every ordinary clip its
shortcut.

The lesson is worth stating once: **a new per-layer compositing decision is not
implemented until every shortcut that skips the compositor has been asked about
it.** Both defects were found by measuring an exported file, not by reading code.

## Measurements

**Blend, two images exported through the real pipeline** (FFV1+PCM, base
`rgb(128,200,60)`, top `rgb(200,100,128)` at `multiply`):

```
measured  (100, 79, 30)
expected  (100, 78, 30)
```

**Mask, one clip at `--mask ellipse --mask-width 5000 --mask-feather 1000`,**
1280×720, frame sampled at five points:

| Position | Before the shortcut fix | After |
|---|---|---|
| centre | 29 | 29 |
| left edge | 76 (the whole picture) | 0 |
| inside the ellipse | 76 | 29 |
| outside it | 225 | 225 |
| top centre | 29 | 0 |

**Chroma key, half green / half orange over a dark blue base:**

```
green-screen area  (20, 20, 120)  the base shows through
subject area       (240, 140, 40) untouched
```

**What each decision costs**, measured on the same 1920×1080 NV12 composite in
`crates/or_render/tests/compose_stage_cost.rs` (median of 20 runs after 3 warmups,
M5/Metal, one video layer plus one RGBA text layer):

| Row | median ms | Δ vs the uncached baseline |
|---|---|---|
| `video_plus_cached_text` | 1.987 | −0.69 (the cache saving) |
| `video_plus_uncached_text` | 2.679 | — |
| `video_plus_keyed_text` | 2.775 | **+0.10** |
| `video_plus_masked_text` | 3.069 | **+0.39** |
| `video_plus_blended_text` | 4.339 | **+1.66** |

The key is nearly free because it is a per-pixel arithmetic branch inside the
pass that already runs. The mask costs a little more because the shape geometry
is evaluated per fragment. **The blend mode is the expensive one**: it ends the
current pass, copies the accumulated frame to a scratch target, and starts a
second pass with blending off, which is a full-frame copy plus a full-frame blend
at the frame size. An all-`Normal` stack never takes that route, so an ordinary
timeline pays nothing.

That is the honest price of correctness here, not a number to optimise away yet:
a cheaper blend would have to read the backdrop without a copy (a framebuffer
fetch or a texture barrier), and neither is available in a portable wgpu pass.

## Gates at `af66d904`

| Host | Rust | Flutter | Journey |
|---|---|---|---|
| macOS M5 | 1 045 passed / 0 failed / 33 ignored | 652 passed | blend-mode, mask-shape, chroma-key PASS |
| Debian i5-13500T | 1 044 / 0 / 33 | 652 discovered, analyze clean | chroma-key PASS (28 steps) |
| Windows Core 5 120U | 1 024 / 0 / 33 | analyze clean | **BLOCKED** — see below |

Repository gate PASS on macOS (1 148 tracked files).

## Limits, stated plainly

**The Windows GUI journeys did not run.** Task Scheduler on that host has stopped
starting any task again: `OrTests5` and `OrKey` were created and invoked, both
sat in `Queued` with `Last Result: 0`, and `Restart-Service Schedule` is denied
from an SSH session. The Rust and Flutter gates ran there and are green; the
three journeys (`blend-mode`, `mask-shape`, `chroma-key`) are **UNVERIFIED on
Windows** and must be re-run in an interactive desktop session.

**Only chroma-key was run on Debian.** The blend and mask journeys were run on
macOS only, so their Debian status is also UNVERIFIED.

**No per-effect cost row exists yet** for the blend copy or the key, because the
existing `compose_stage_cost` lane measures the NV12 path and these features read
back RGBA. Adding rows there is the next measurement task, not a claim.

**Adjustment layers, LUT grading and alpha export are not in this round.** The
matrix now says so explicitly instead of leaving them as "missing" beside a
feature that shipped.

# The round that moved nine capability rows, and what it did not touch

Date: 2026-11-15. Revisions `7183651c` → `ecb88a56`.

This page is the index for one working round: it lists what shipped, what each
slice costs, and — the part that matters more — what is still missing. Every
claim here has its own page; this one exists so a reader does not have to
reconstruct the round from fifteen commits.

## Shipped, in the order it landed

| Slice | Revision | Capability row it moved | Cost or limit |
|---|---|---|---|
| Blend modes | `9ca907ab` | `MISSING` → **EXISTING_GOOD** | +1.66 ms/layer on M5/Metal, one full-frame copy |
| Masks (rect/ellipse, feather, rotation, invert) | `6e51f7a3` | `MISSING` → **EXISTING_GOOD** | +0.39 ms/layer |
| Chroma key + spill suppression | `f6ccb6bf` | `MISSING` → **EXISTING_GOOD** | +0.10 ms/layer |
| Compositor cost lane | `42a8c714` | evidence, not a capability | 20 runs per row, median |
| Audio track mixer (gain/pan) | `c603ba74` | `MISSING` → **EXISTING_GOOD** | — |
| Eight colour effects | `a0384773` | `EXISTING_DEFICIENT` → **EXISTING_GOOD** | CPU RGBA pass |
| Ten transitions | `e0770969` | `EXISTING_DEFICIENT` → **EXISTING_GOOD** | — |
| Effect bypass | `6d26fcb2` | `MISSING` → **EXISTING_GOOD** | one `u32` on the clip |
| EQ + compressor | `4ef9aefa` | `MISSING` → **EXISTING_GOOD** | two stages in the per-clip chain |
| EQ/compressor in the panel | `b52d1ef9` | the row's GUI half | gains only; frequencies on the CLI |
| Acceptance project A | `738fff9f` | proof for compositing | 240 frames in 1.0–1.6 s |
| Acceptance project C | `df2055a2` | proof for audio | 330 s timeline, 8 cues measured |
| Effect reorder + removal | `54c0a00b` | `MISSING` → **EXISTING_GOOD** | one row at a time, not drag |
| Bypass mask follows the effect | `426eb2ed` | defect fix | — |
| Animation sampling lanes | `8cc2a9b4`, `e7276a4b` | closes the AC12a gap | sampler, not pixel goldens |
| ADR 0016 | `ecb88a56` | architecture record | — |

## Six defects the round found in its own new code

Worth listing together, because five of the six were **silent** and every one was
caught by a measurement rather than by reading:

1. **A blended layer took the NV12 fast path**, whose shader has no backdrop — so
   multiply changed a 128-step ramp by 4 steps instead of 48. Found by exporting
   and sampling the file.
2. **A masked layer took the covering fast path**, so a half-width ellipse
   exported as the whole picture. Found the same way.
3. **The transition picker listed three kinds while the renderer drew ten**, and
   the dropdown threw in the inspector. Found by opening it.
4. **`_applyTransitionPreset` never raised the modified flag**, so a chosen
   transition left the project unchanged. Found by reading the saved file.
5. **`set_timeline_track_state` rebuilt the state and dropped gain/pan**, so the
   mixer journey passed while the file stayed at unity. Found by reading the
   saved file — after the journey had already reported PASS.
6. **The bypass mask bit named a position while the CLI removed entries under
   it**, so one edit was refused as "invalid arguments" and another silently
   switched off the wrong effect. Found by trying to zero a bypassed effect.

The lesson that generalises: **a UI assertion is not a persistence assertion.**
The harness now has `expect_file_json` and an `{"absent": true}` form for exactly
this reason.

## What is still missing, stated plainly

- **The effect graph is a flat struct.** There is no scope (clip/track/adjustment
  layer/master), no versioning, no migration. ADR 0016 explains why the three
  new primitives are layer properties; it does not claim the stack is a graph.
- **No adjustment layers, no track-level effects, no nested sequences.**
- **No colour-grading workspace**: no curves, no wheels, no scopes, and no LUT
  (`.cube`) support. The eight colour effects are fields, not a grade suite.
- **No audio buses, routing, metering, automation curves, reverb/delay/chorus or
  pitch shift.** The chain is gate → EQ → compressor, per clip, then the track
  fader.
- **No effect browser**: categories, search, favourites and saved presets do not
  exist; the inspector is a list of fields.
- **No code-to-video engine adapters.** The companion catalog still holds ffmpeg,
  node, lottie and gltf, and "linked composition" — keep the source, re-render on
  demand — is not implemented anywhere.
- **No asset library with licence metadata.**

## Host state at the end of the round

| Host | Revision | Rust | Flutter |
|---|---|---|---|
| macOS (M5) | `ecb88a56` | 1 011 passed / 0 failed / 33 ignored this round, 1 078 after | 652, analyze clean |
| Debian (i5-13500T) | `ecb88a56` | 1 077 passed / 0 failed / 33 ignored | analyze clean |
| Windows (Core 5 120U) | `426eb2ed` (last reachable) | 1 050 passed / 0 failed / 33 ignored | analyze clean |

**Windows went unreachable again during this round** (`ssh: connect to host
192.168.1.240 port 22: Operation timed out`) and its Task Scheduler had already
stopped starting tasks, so the journeys added this round — `audio-eq`,
`effect-stack-order` — are **verified on macOS and Debian only**. The Rust and
Flutter rules they rely on are verified on all three.

Acceptance project A passes on **macOS and Debian**; project C passes on
**macOS and Debian**, with matching measurements (cue levels within 0.1 dB, duck
depth 11.1 vs 11.2 dB).

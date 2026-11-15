# Mission status — OR Unified Production Ecosystem

Last reviewed: 2026-11-15
Revision: `0e20b66f`
Goal: `goal-24f2ec33-1075-44fa-98ac-e76bf7906705`

## What this mission set out to do

Two pillars at once — code-to-video and generative visual production, and
professional editing and creative production — as real capabilities in the product
rather than a catalogue or a filter list, plus the bug hunt, the Rust quality work
and the UI/UX that makes them usable. Local only: no push, no PR, no tag, no release.

## Where it stands, item by item

| # | Item | State | Evidence |
|---|---|---|---|
| 1 | Capability matrix classified by code + renderer + GUI | **DONE** | `docs/reference/capability-matrix.md` (nine rows moved this round) |
| 2 | Unified architecture: one model, one compositor, one mixer | **PARTIAL** | layer properties (blend/mask/key) and the clip DSP chain are one path; the *effect graph* is still a flat list with no scope or versioning — ADR 0016 records why the three primitives are layer properties |
| 3 | Multi-layer compositing | **EXISTING_GOOD** for what exists | ten blend modes, rectangle/ellipse masks with feather and rotation, chroma key with spill, PiP through transform, track ordering; **no adjustment layers, no track-level effects, no nested sequences, no polygon/bezier masks, no luma or alpha key** |
| 4 | Transform, motion, spatial | **PARTIAL** | position/scale/rotation/anchor/crop/opacity, speed ramp, freeze, reverse; keyframes on x/y/scale/rotation/opacity with six easings; **no corner pin, no motion tracking, no stabilization, no motion blur, no time-remap curve editor, no optical flow** |
| 5 | Effects library | **PARTIAL** | twelve effects (colour + blur + sharpen + posterize + vignette), bypass, reorder, removal; **no LUT, no curves/wheels/scopes, no glow, no grain, no directional/radial blur, no stylize family** |
| 6 | Transitions | **PARTIAL** | ten kinds with deterministic frames and both-ends claims; **no movement, light or creative families beyond push and glitch; no per-transition direction or easing** |
| 7 | Effect-stack UX | **PARTIAL** | reorder, remove, bypass (single and whole stack), reset, save/reopen; **no drag, no copy/paste stack, no presets, no favourites, no search** |
| 8 | Audio graph | **PARTIAL** | clip gain/pan/fades, track gain/pan, ducking, gate → EQ → compressor per clip; **no buses, no routing, no master bus, no metering, no automation curves, no reverb/delay/chorus/pitch, no limiter** |
| 9 | Audio asset browser | **MISSING** | — |
| 10 | Code-to-video | **PARTIAL** | the scene path (source → validated MotionScene → still or clip) and companion renders with provenance; **no engine adapters, no linked composition, no manifest/preflight** |
| 11 | Asset library with licences | **MISSING** | — |
| 12 | UI/UX for all of it | **PARTIAL** | every shipped primitive is reachable in the inspector and journey-tested; **no effects browser, no grading workspace, no mixer panel beyond the track dialog** |
| 13 | Bug hunt with regression tests | **ONGOING, 12 fixed** | see the list below |
| 14 | BeautifulRust | **PARTIAL** | the new code is reviewed as it lands; **the ten-domain audit of the whole tree is not redone this round** |
| 15 | Three-host performance | **PARTIAL** | measured on macOS and Debian in the acceptance scripts; **no release-build benchmark table this round, and Windows is unreachable** |
| 16 | Acceptance projects A–E | **DONE** | A, B, C, E on macOS + Debian; D on macOS and Debian's scene path |
| 17 | Docs/specs/ADRs updated in the same round | **DONE** | R3a–R3g, R8b–R8e, R10b–R10c, R19, AC12a–AC21, ADR 0016, 23 evidence pages |
| 18 | Three hosts at one revision, clean trees | **DONE** | macOS, Debian and Windows all at `0e20b66f`, trees clean (Windows carries only the pre-existing untracked `.cargo/`) |
| 19 | Final report in Vietnamese | **DONE** | delivered with the round |

## The sixteen defects fixed in this mission, each with a test that fails without the fix

1. **Only the clip at 0 s was audible** — the cached mixer compared source-time chunk timestamps against timeline-time block bounds.
2. **`set-text` could not reach a caption past the first 100** — it read page zero only.
3. **`tools/or` was a 0-byte file that exited 0 for every command.**
4. **`motion layout` reported no ink bounds**, so an agent had to render frames to find clipped text.
5. **A glyph that cannot be drawn was silent** — now every authoring verb refuses it.
6. **A scripted project could not export** — sequence frame rate and canvas were never stated.
7. **A windowed audio decode started without codec history** (AAC-in-MP4 declares `initial_padding` 0).
8. **The decode trim discarded the sample straddling a range**, leaving a hole at every block boundary.
9. **A save left its own autosave sidecar behind**, so reopening offered to recover a checkpoint the save had just made redundant.
10. **Undoing back to the saved content still said "Unsaved"** — the comparison included the revision.
11. **Reset removed four of twelve effects** — `identity` marked only the original four as modified.
12. **The bypass bit named a position** while the CLI removed entries under it: one edit refused with no explanation, another silently switched off the wrong effect.
13. **A deleted source said only "FFmpeg operation failed"** — nothing named the cause or the action.
14. **The effect stack could not be reordered or emptied.**
15. **The compact track header gained a fifth control it had no room for** — 25 px of overflow, caught by the compact guards.
16. **A geometry regression in this round's own row layout**: the mixer button's tap target, fixed by dropping the redundant kind icon at compact width and reserving less space.

## Honest gaps that must not be glossed

- **Windows GUI journeys for this round were never run.** Its Rust and Flutter lanes
  are green at `0e20b66f`, but Task Scheduler will not start a task in the
  interactive session and the harness over SSH is session 0, which the mission
  forbids substituting. So `audio-eq`, `effect-stack-order`, `blend-mode`,
  `mask-shape`, `chroma-key`, `colour-grading`, `transition-picker`,
  `effect-bypass` and `track-mixer` are **macOS and Debian only**.
- **One Windows save flake is classified, not fixed**: a `DestinationBusy` save in a
  full parallel suite (one in two runs, passing alone), with the retry window and the
  caller-retry decision recorded in
  `docs/evidence/2026-11-15/windows-save-sharing-flake.md`.
- **The effect graph is not a graph.** The mission's §2 asks for typed nodes with
  scope, versioning and migration; what exists is a flat `Vec<EffectReference>` plus
  three layer properties. ADR 0016 explains the layer properties; it does not claim
  the graph.
- **No colour-grading workspace, no LUT, no scopes.** The colour effects are fields.
- **No audio buses, metering, automation or time-based effects.**
- **No engine adapters and no linked composition** for code-to-video.
- **No asset library**, and therefore no licence matrix for assets (the dependency
  licence posture is in `docs/reference/security-licensing.md`).
- **No release-build benchmark table this round.** The acceptance scripts measure
  correctness, not throughput; the last measured rows predate this work.

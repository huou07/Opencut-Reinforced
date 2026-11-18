# Capability matrix — what OR can actually do today

Last reviewed: 2026-11-17
Revision audited: `ba34dc36`, refreshed after the MotionScene render-profile round

This page is the honest inventory the production mission asks for. Every row was
classified from **three** sources, not one: the Rust model and its validation, the
renderer/mixer code that consumes it, and the GUI surface a person can reach. A row
is not COMPLETE because an API exists — it is COMPLETE only when a user can reach it,
change it, undo it, save it, reopen it, and see it in preview *and* export.

Classification:

| Class | Meaning |
|---|---|
| **EXISTING_GOOD** | Works end to end, has tests, and the GUI exposes it |
| **EXISTING_DEFICIENT** | Exists and works, but the behaviour, coverage or UX is below the bar |
| **PARTIAL** | Some layers exist; a required piece is missing |
| **MISSING** | Nothing in the tree does this |
| **BLOCKED** | Needs a decision, a licence or hardware the project cannot assume |

## 1. Project, timeline and editing

| Capability | Class | Where | Notes |
|---|---|---|---|
| Project model, save/reopen, schema migration | EXISTING_GOOD | `crates/or_core/src/project_document.rs` | schema 12, revision-checked, recovery sidecar; clip settings serialise through a frozen mirror (`DurableClipSettings`), so a domain rename cannot move the file |
| Undo/redo as state restore | EXISTING_GOOD | `application/history.rs` | one entry per gesture (editing R9) |
| Tracks: video, audio, text, caption | EXISTING_GOOD | `timeline.rs` | lock/visible/muted/solo |
| Clips: insert, move, trim, split, slip, roll, slide, ripple delete, duplicate | EXISTING_GOOD | `application/timeline.rs` | re-cut keeps animation (R6a) |
| Exact rational time | EXISTING_GOOD | `or_core::time` | half-open ranges |
| Speed, reverse, freeze | EXISTING_GOOD | `ClipContent::Media` | reverse now silences the clip (AC13) |
| Markers, snapping | EXISTING_GOOD | `timeline.rs` | |
| Nested/compound sequences | **MISSING** | — | a sequence inside a sequence |
| Track-level effect stack | EXISTING_GOOD | `TrackState::effects`/`bypassed`; track header menu → `Track effects…` reusing the effect browser; `timeline set-track-state --brightness/--contrast/--saturation/--blur-radius/--clear-effects` | a track holds non-overlapping clips, so grading the one layer it draws is grading the track — no stack boundary needed. Track effects run **after** clip effects. The dialog reaches all twelve effects; the CLI flags cover four. Evidence: `docs/evidence/2026-11-17/{track-effects,track-effects-ui}.md` |
| Adjustment layers | **EXISTING_GOOD** | a clip grades everything composited below it and draws nothing of its own; `--adjustment true|false`, the inspector switch, the packed path, and the NV12 export (eagerly, since a grade must wait for its backdrop). **A mask now confines the grade**: `AdjustmentLayer.mask` exists and `mask_coverage_cpu` mirrors the shader's geometry, because the bridge was dropping `clip.mask` and a masked grade covered the whole frame | an animated mask and an alpha channel in the delivered video do not; the queued NV12 path still refuses an adjustment layer. Evidence: `docs/evidence/2026-11-16/adjustment-layers.md`, `docs/evidence/2026-11-18/adjustment-layer-mask.md`, `scripts/acceptance_adjustment.py` |
| Group/link audio-video | **MISSING** | — | |

## 2. Compositing and transform

| Capability | Class | Where | Notes |
|---|---|---|---|
| Multi-layer compositing, premultiplied alpha | EXISTING_GOOD | `or_render::composite_layers` | one compositor, two readback layouts |
| Transform: position, scale, rotation, anchor, crop, opacity | EXISTING_GOOD | `from_core::Transform` | WGSL vertex transform |
| Keyframes on opacity/x/y/scale/rotation, 6 easings | EXISTING_GOOD | `ClipAnimation` | bounded 64/channel |
| Blend modes (Normal, Multiply, Screen, Overlay, Add, Darken, Lighten, Difference, Hard light, Soft light) | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs::BlendMode`; `crates/or_render/src/lib.rs::BLEND_LAYER_SHADER`; `timeline set-clip-visual --blend`; inspector chip row | Ten typed modes, evaluated by the compositor over the real backdrop; RGBA/NV12 parity lane; a blended layer costs one full-frame copy and refuses the direct paths. Masks, chroma key and adjustment layers remain separate rows |
| Masks (rectangle, ellipse) with feather, rotation and inversion | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs::Mask`; `crates/or_render/src/lib.rs::mask_coverage`; `timeline set-clip-visual --mask`; inspector MASK row | Geometry in the layer's own space, so the mask follows the picture through every transform. Polygon and bezier paths, matte tracking and keyframed masks remain separate rows |
| Chroma key with spill suppression | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs::ChromaKey`; `crates/or_render/src/lib.rs::chroma_coverage`; `timeline set-clip-visual --key-color`; inspector CHROMA KEY row | Matte computed in chroma so an unevenly lit screen still keys; similarity, smoothness and spill are separate controls. Luma key and alpha key remain separate rows |
| Picture-in-picture, split screen | PARTIAL | transform only | no preset UI; a user must set x/y/scale by hand |
| Corner pin / perspective | **MISSING** | — | |
| Motion tracking / stabilization | **MISSING** | — | |
| Motion blur (directional streak) | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs` `EffectReference::MotionBlur`, `crates/or_render/src/lib.rs` `streak_line`, inspector `inspector-visual-motion_blur_distance`/`_angle`, CLI `--motion-blur-distance`/`--motion-blur-angle`, journey `scripts/ui_scenarios/motion-blur.json` | Centred on the subject, so the angle is orientation, not travel. 64 px bound. Spec R3n. |
| Motion blur (temporal accumulation) | **MISSING** | — | Integrating several frames weighted by a shutter interval — needs a decoder contract that survives cuts, freezes and speed ramps. Deliberately not claimed by the streak above. |

## 3. Effects

| Capability | Class | Where | Notes |
|---|---|---|---|
| Effect set: brightness, contrast, saturation, gaussian blur | EXISTING_GOOD | `EffectReference`, inspector EFFECTS row | spec R3 |
| Effects applied CPU-side on RGBA before compositing | EXISTING_GOOD | `process_visual_rgba` | parity-tested |
| Effect stack ordering | EXISTING_GOOD | `Vec<EffectReference>` | max 16 |
| Effect presets (chips), apply/reset | EXISTING_GOOD | inspector | Reset clears all twelve plus blend/mask/key |
| Exposure, temperature, tint, vibrance, hue rotate | EXISTING_GOOD | `EffectReference`, inspector COLOUR AND LOOKS | multipliers/rotation, never offsets; golden lanes |
| Vignette, sharpen, posterize | EXISTING_GOOD | `EffectReference`, inspector COLOUR AND LOOKS | posterize lands on 0/85/170/255 |
| Per-effect enable/bypass | EXISTING_GOOD | `VisualSettings::bypassed`, inspector switch, `--bypass` | a bypassed entry keeps its place and its values |
| Effect and transition catalogue: search, categories, swatches | EXISTING_GOOD | `or_core::effect_catalog`, `or effects list/preview`, inspector EFFECT LIBRARY | search matches tags and summaries, not only labels; every swatch is drawn by the render pass an export uses; a pick writes the catalogue's own default through the same apply path as a typed value. Evidence: `docs/evidence/2026-11-16/effect-library.md` |
| Saved effect presets | EXISTING_GOOD | `or_core::EffectPreset`, `or effects presets`, `--preset`, inspector SAVED LOOKS | a look carries the grade, the bypasses and the blend mode and never the framing; one store at `~/.or/presets`, atomic writes, refused rather than repaired. Evidence: `docs/evidence/2026-11-16/effect-presets.md` |
| Favourites and recents | EXISTING_GOOD | `or_core::effect_usage`, bridge `effect_usage`/`toggle_effect_favourite`, inspector FAVOURITES and RECENT groups | append-only favourites, recents newest-first and capped at 8, pruned against the catalogue so a renamed entry cannot linger; a broken file is an empty history rather than a failed panel. Evidence: `docs/evidence/2026-11-16/effect-favourites-and-recents.md` |
| Tone curves (master + RGB, monotone, ordered) | EXISTING_GOOD | `or_core::ToneCurve`, `--curve-*`, inspector TONE CURVES | points not a table; no overshoot; master before channel; after the stack, before transitions; identity stored as absent. Evidence: `docs/evidence/2026-11-16/tone-curves.md` |
| Color grading workspace (wheels, scopes) | EXISTING_GOOD | `or_core::colour_wheels`, `or_render::scopes`, `apps/or_app/lib/screens/{curve_editor,scopes_panel}.dart`, inspector WHEELS / TONE CURVES, Scopes tool | three wheels whose zone weights sum to 1 at every luma, a draggable curve graph that samples the engine's own monotone cubic at every horizontal pixel, and a histogram/waveform/vectorscope read at publish time. Evidence: `docs/evidence/2026-11-16/{colour-wheels,scopes,curve-editor}.md` |
| LUT 1D/3D, `.cube` | **EXISTING_GOOD** | or_core `Lut`/`LutLibrary`, renderer `apply_lut`, CLI `or lut`, inspector LOOKUP TABLE | 1D ramps and trilinear 3D cubes, stored in `<project>.or-luts/` and referenced by name; domain 0..1 only; order effects → curves → table → transitions; journey `lut-look.json` |
| Glow/bloom, film grain | **EXISTING_GOOD** | `Glow` and `Grain` in `crates/or_core/src/timeline.rs`; `glow_pixels`/`grain_pixels` in `crates/or_render/src/lib.rs`; inspector `glow_*`/`grain_*`; CLI `--glow-*`, `--grain-*` | The glow adds rather than redistributes, with a fixed threshold; the grain is a hash of the cell, so it is the same grain in preview and export |
| Shadow/highlight recovery | **EXISTING_GOOD** | `EffectReference::ShadowHighlight` in `crates/or_core/src/timeline.rs`; `shadow_highlight_pixels` in `crates/or_render/src/lib.rs`; inspector "Lift shadows (%) / Recover highlights (%)"; CLI `--shadow-lift`, `--highlight-recover`; catalogue entry with a real swatch | A gamma lift (black stays black) and a soft-knee roll (distinct near-whites stay distinct), five lanes including four proven-red mutants. **Local contrast DOES ship now** as `EffectReference::Clarity` (a box average at a 16–64 px radius subtracted and added back at a luminance amount, so a flat field and a wide ramp stay put while structure separates), with `--clarity`/`--clarity-radius`, an inspector pair, a catalogue entry and six lanes plus two proven-red mutants (`docs/evidence/2026-11-18/clarity.md`). **Face-aware and skin-aware correction and video denoise are NOT built**: there is no face detector in the tree. Evidence: `docs/evidence/2026-11-17/shadow-highlight.md` |
| Stylize (glitch, pixelate, edge, sketch, VHS) | **MISSING** | — | posterize only |
| Blur variants (directional, radial, zoom) | **EXISTING_GOOD** | `MotionBlur` (streak), `SpinBlur` (arc), `ZoomBlur` (radius) in `crates/or_core/src/timeline.rs`; kernels `streak_line`/`spin_line`/`zoom_line` in `crates/or_render/src/lib.rs`; inspector fields `spin_blur_sweep`/`zoom_blur_amount`; CLI `--motion-blur-*`, `--spin-blur`, `--zoom-blur` | Three kernels because they are three questions; spec R3o; journey `spin-zoom-blur` |
| Effect search / categories / favourites | EXISTING_GOOD | `effect_browser_panel.dart` in the inspector EFFECT LIBRARY | one row above, seen from the browsing side |
| Effect-stack reorder, saved presets | EXISTING_GOOD | inspector stack rows, `_moveEffect`/`_removeEffect`, `or_core::EffectPreset` | reorder is **arrow buttons, not drag**: a stack row names an effect by its kind code, so a drag would have to disambiguate two rows of one kind. Copy/paste of a stack is not implemented — saving a look and applying it is the reachable form. Journey `effect-reorder-remove.json` |
| Typed effect graph with scope + versioning | **PARTIAL** | discovery, bounds and the CLI schema are one table (`EffectReference::parameters`); the renderer's duplicate bounds table is gone; and the on-disk settings shape is now a frozen `DurableClipSettings` mirror, so a domain rename fails a drift lane instead of silently rewriting the format | a mirror is not yet a ledger: effect parameters are still per-variant struct fields, so one effect kind cannot vary its parameter names, and a render still does not pin its own settings snapshot |

## 4. Transitions

| Capability | Class | Where | Notes |
|---|---|---|---|
| Fourteen transitions: cross dissolve, three fades, wipe, diagonal wipe, radial wipe, iris, barn door, push, glitch, whip pan, light leak, film burn, morph | EXISTING_GOOD | `TransitionKind::ALL`, inspector TRANSITIONS row | one list feeds CLI, bridge and picker; each kind declares its arrival (`TransitionArrival`) so the renderer and the contract lane read one place; both-ends, determinism and "no two kinds render the same picture" lanes; evidence `docs/evidence/2026-11-17/creative-transitions.md` |
| Duration per transition | EXISTING_GOOD | `TransitionReference` | |
| Direction, easing per transition | PARTIAL | — | the kind names the direction (PushLeft); there is no separate field |
| Transition preview in a picker | PARTIAL | chips with names | no animated preview in the picker |
| Same-track vs cross-track distinction | EXISTING_GOOD | spec R4 | transition is clip-local |

## 5. Audio

| Capability | Class | Where | Notes |
|---|---|---|---|
| Timeline audio, per-clip position, sample-accurate mixing | EXISTING_GOOD | `preview.rs` mixers | fixed 2026-11-15 (source/timeline clocks) |
| Clip gain, pan, fade in/out | EXISTING_GOOD | `AudioSettings` | |
| Noise gate / noise reduction | EXISTING_GOOD | `or_audio::NoiseGate` | state carries across blocks |
| Ducking (sidechain by voice track) | EXISTING_GOOD | `apply_timeline_clip_duck` | splits the ducked clip |
| Track mixer (gain/pan per track) | EXISTING_GOOD | `TrackState::with_mix`, `apply_track_mix`, the track-mix dialog | pan is a balance, not a rotation |
| Master bus | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs` `MasterBus`, `crates/or_audio/src/lib.rs` `Limiter`, `crates/or_app_bridge/src/preview.rs` `apply_master_bus`, Level panel `meter-master-gain`/`meter-master-ceiling-*`, CLI `timeline set-master` | One gain and one optional ceiling, gain before ceiling, preview and export through one helper. Spec R8m. |
| Buses and routing | **MISSING** | — | A named bus with its own effects that tracks feed; the master is not one, because a bus can be several |
| Three-band EQ | EXISTING_GOOD | `or_audio::Equalizer`, `inspector-eq-toggle` | gains in the panel, frequencies and Q on the CLI |
| Compressor | EXISTING_GOOD | `or_audio::Compressor`, `inspector-compressor-toggle` | soft knee, no sidechain |
| Echo / delay | **EXISTING_GOOD** | `crates/or_core/src/timeline.rs` `EchoSettings`, `crates/or_audio/src/lib.rs` `Echo`, inspector `inspector-echo-toggle`, CLI `--echo-*` | One tap with feedback and damping inside the loop; send-and-return. Spec R8n. |
| Reverb, chorus, pitch shift | PARTIAL | `ReverbSettings` + `or_audio::Reverb` (Schroeder–Moorer: four damped combs, two allpasses, pre-delay scaled by size), inspector `ROOM` section, CLI `--reverb-*` | **Reverb ships** per clip and per file, with an inspector section that applies three times in a widget lane so an untouched section cannot invent a room (`docs/evidence/2026-11-18/reverb.md`). **A chorus ships too** — a swept short delay with interpolated reads, up to three voices a third of a cycle apart, a send and return, applied after the echo and before the room, with a CLI surface (`--chorus-rate/-depth/-mix/-voices`, `--clear-chorus`), a `DOUBLE` inspector section and six audio lanes; its CLI flags were first wired to `Options::flag` for value flags, so every write stored nothing while the help advertised them, and the lane that catches that goes through the verb (`docs/evidence/2026-11-18/chorus.md`). **Pitch shift is still not built**: moving the dry signal's pitch is a phase vocoder or a resampler with time alignment, not another delay line |
| Volume/pan automation curves | EXISTING_GOOD | `AudioSettings.gain_automation`/`pan_automation`, `--gain-curve`/`--pan-curve`, `KeyframeTrack` with six easings | clip-scope only: a curve is a change over the fader and is evaluated per sample, measured in the delivered file (`-21.7/-27.1/-32.5/-25.9 dB` against a flat control). No panel editor yet. Evidence: `docs/evidence/2026-11-17/audio-automation.md` |
| Integrated loudness (LUFS) | **EXISTING_GOOD** | `LoudnessMeter` in `crates/or_audio/src/meter.rs`; `LoudnessView` on the preview state; the readout in `meter_panel.dart` | BS.1770 K-weighting, 400 ms gated blocks, absolute + relative gates; verified against `ffmpeg ebur128` (−21.8 LUFS both). Spec R8o. |
| True-peak metering (dBTP) | **EXISTING_GOOD** | `TruePeakMeter` in `crates/or_audio/src/meter.rs`; `Loudness.true_peak_dbtp`; `LoudnessView.true_peak_dbtp`; the Levels readout in `meter_panel.dart` | 4× oversampling with BS.1770-4 Annex 2's own filter, verified against `ffmpeg ebur128` at **0.01 dB** (−17.60 dBTP both) on the repository fixture. Spec R8p. The "3.0 dB gap" this row used to record was **not** an inter-sample peak — it was FFmpeg's mono→stereo upmix, a 3.01 dB pan law OR's decoder also applies; the evidence page records the correction |
| Spectrum analyser | EXISTING_GOOD | `docs/evidence/2026-11-18/spectrum-analyser.md` | A radix-2 FFT in `or_audio::spectrum` (2048 points, Hann window, 32 log bands from 40 Hz to 16 kHz, loudest bin per band), a rolling window fed from the summed output, and a `SpectrumPanel` under the loudness readout with the band edges travelling in the snapshot rather than hard-coded. Eight audio lanes and nine Dart lanes. **Not built:** no per-track spectrum, no click-a-band-to-cut EQ, no spectrogram. The leakage lane first passed with the window DELETED — 43 dB is what an unwindowed transform measures at that distance — and its threshold is now between the two measured gaps |
| Waveform display | EXISTING_GOOD | timeline clip body | |
| Audio asset browser / SFX library | **MISSING** | — | import + media library only |

## 6. Text, motion graphics and code-to-video

| Capability | Class | Where | Notes |
|---|---|---|---|
| Text and caption clips, rich formatting | EXISTING_GOOD | `TextFormatting` | font, size, weight, align, colour, background |
| Caption import/export (SRT/VTT), transcription | EXISTING_GOOD | CLI + app | |
| MotionScene: typed scene JSON → raster | EXISTING_GOOD | `or_render::motion` | ink bounds, glyph coverage. **CPU only, by design and by history: no adapter is opened and no GPU path ever existed.** Measured at `ba34dc36`+ on the M5: `rasterize` p50 **29.1 ms/frame** over 32 authored scenes (was 209.0 ms before this round), `evaluate` p50 0.054 ms, and end to end through the materialiser **10.4 ms/frame / 95.8 fps** on a 566-frame scene. A GPU rasteriser is not claimed. Evidence: `docs/evidence/2026-11-17/motion-render-profile.md` |
| Motion library (save/instantiate assets) | EXISTING_GOOD | `api::motion_library` | |
| Motion presets (title animations) | EXISTING_GOOD | `ClipAnimation` presets | |
| Code-to-video: HTML/CSS/JS/Three/Manim/D3/… | **PARTIAL** | companion tools (ffmpeg, node, lottie, gltf) | no engine adapters, no linked composition |
| Linked composition (re-render on demand) | **MISSING** | — | |
| SVG import as editable vector layer | PARTIAL | companion gltf/svg paths | rasterised, not editable |
| Lottie/dotLottie playback | PARTIAL | runtime support in media | not as a live editable layer |
| Rive | **MISSING** | — | |
| Shader authoring (WGSL/GLSL) by a user | **MISSING** | — | fixed shaders only |

## 7. Assets, presets, plugins

| Capability | Class | Where | Notes |
|---|---|---|---|
| Template library on Home | EXISTING_GOOD | `templates` spec | starter projects |
| Companion tools (ffmpeg, node, lottie, gltf) | EXISTING_GOOD | `external-tools` spec | install/launch/provenance |
| Transition presets saved by a user | **MISSING** | — | *effect* presets are saved (see section 3); a transition preset would be a named kind+duration+curve, and nothing stores one yet |
| Creative asset library (SFX, LUTs, overlays, models) | **MISSING** | — | |
| Plugin system (OpenFX/LV2/CLAP/VST3) | **MISSING** | — | |
| Asset provenance + licence metadata | PARTIAL | media provenance exists | not enforced for presets/assets |

## 7a. Agent surface (CLI and MCP)

| Capability | Class | Where | Notes |
|---|---|---|---|
| Project, timeline, media, effect, export reads and mutations over the CLI | **EXISTING_GOOD** | `crates/or_cli/src/commands.rs`, `crates/or_cli/src/main.rs` | one verb per operation with `--json`, `commands`/`queries` catalogues, `--attach` through a pointer or descriptor. A nested verb answers `--help` with its own usage line, selected from the one static block by whole-word prefix (`help_lines_for`), and a verb the CLI does not have exits 2 rather than printing every other verb (`docs/evidence/2026-11-17/verb-help.md`) |
| MCP server for external agents | **EXISTING_GOOD** | `crates/or_cli/src/mcp.rs` | **three tools**: `project_status`, `timeline_overview`, `run_cli`. Every other tool was a wrapper around exactly one CLI verb and was removed |
| Capability discovery | **EXISTING_GOOD** | `or capabilities --json` (`CORE_CAPABILITY_IDS` in `crates/or_core/src/lib.rs`) | **twenty ids grouped by surface**, not the three bootstrap ids it used to report: an agent asking the discovery verb learned only that the core could identify itself. Both lanes that covered it asserted the array LITERAL, so nothing could notice — the lanes now assert properties, and each surface is bound to an entry point taken as a function value so renaming one is a compile error (`docs/evidence/2026-11-18/capability-discovery.md`) |
| MCP/CLI capability matrix | **EXISTING_GOOD** | `docs/features/assistant.md` § "three tools"; `docs/evidence/2026-11-17/mcp-dedup.md` | the rule, every removed tool with the verb that replaces it, and the two capabilities that survive because the CLI cannot express them |

## 8. Preview, export, performance

| Capability | Class | Where | Notes |
|---|---|---|---|
| Preview/export parity lanes | EXISTING_GOOD | `or_render/tests/preview_export_parity.rs` | PSNR ≥30 dB |
| Acceptance projects A–E with measured claims | EXISTING_GOOD | `scripts/acceptance_{compositing,cinematic,audio,code_video,full_production}.sh` | each claim proven able to fail; A/B/C/E on macOS + Debian, D on macOS (+ Debian's scene path) |
| Export: MP4/H.264, WebM/VP9, MKV/FFV1+PCM | **EXISTING_GOOD** | `or_media::encoder`; `or export formats` reports what the packaged build really carries | hardware H.264 where present. Evidence: `docs/evidence/2026-11-17/export-runtime-audit.md` |
| Export: audio-only WAV stem | **EXISTING_GOOD** | `or_media::WavPcmExportWriter` (`crates/or_media/src/audio_export.rs`); `ExportProfile::WavPcmS16le`; `export_audio_stem` in `crates/or_app_bridge/src/preview.rs`; CLI `--destination x.wav` / `--profile wav` | renders no frame at all — 1.035 s for the 10:00 project against 66.2 s as MP4, `ffprobe` duration=600.000000, four lanes that read their own output back through FFmpeg.  Evidence: `docs/evidence/2026-11-17/wav-stem-export.md` |
| Export: PNG image sequence | **EXISTING_GOOD** | `or_media::PngSequenceExportWriter` (`crates/or_media/src/sequence_export.rs`); `ExportProfile::PngSequence`; `export_png_sequence` in `crates/or_app_bridge/src/preview.rs`; CLI `--destination DIR.png` / `--profile png` | 18 000 numbered RGBA PNGs for the 10:00 project in 72.2 s (3.4 GB); `ffprobe` reports `pix_fmt=rgba`, IHDR colour type 6; five lanes, two of which had to be rewritten because the first was vacuous. **No TIFF/EXR** (not in the pinned build), **no audio**, **no dialog entry**, **no resumable sequence**. Evidence: `docs/evidence/2026-11-17/png-sequence-export.md` |
| Export cancel/finalize/publish receipt | EXISTING_GOOD | fixed 2026-11-14 | |
| Cached vs streaming audio mixer parity | EXISTING_GOOD | fixed 2026-11-15 | |
| Colour wheels (shadows/midtones/highlights) | EXISTING_GOOD | three zone-weighted wheels with a pointer pad, a CLI flag and a real-export measurement | `docs/evidence/2026-11-16/colour-wheels.md` |
| Scopes (histogram, waveform, vectorscope) | EXISTING_GOOD | measured once per published frame, drawn in a Scopes tool beside the viewer; rec.601 weights and the tie rule pinned by tests | `docs/evidence/2026-11-16/scopes.md` |
| Effect favourites and recents | EXISTING_GOOD | star and use history in `~/.or/usage`, pruned to what the catalogue can still apply; shortcuts sit above the categories | `docs/evidence/2026-11-16/effect-favourites-and-recents.md` |
| Third-party licence audit | EXISTING_GOOD | `scripts/licence_audit.py` checks all 372 crates in the locked graph against one allowlist and runs in the repository gate; proven able to fail | `docs/evidence/2026-11-16/dependency-licence-audit.md` |
| Curve graph editor | EXISTING_GOOD | a draggable graph per channel — master, red, green and blue — that samples the engine's own interpolant, with the text form kept beside it | `docs/evidence/2026-11-16/curve-editor.md` |
| GPU effect path | **MISSING** | — | effects are CPU RGBA rewrites |
| Dirty-region / partial re-render | **MISSING** | — | a change re-renders the frame |
| Render-plan compiler (dead-node, fuse, reuse) | **MISSING** | — | no graph to compile yet |

## Priorities

| # | Item | Class today | Why first |
|---|---|---|---|
| 1 | Typed effect graph with scope and versioning | PARTIAL | every later feature writes into it; bypass already works as a per-entry bit. Bounds, discovery and the CLI schema are one table (`EffectReference::parameters`, R3q), and the on-disk settings shape is separated from the live type (`DurableClipSettings`, two drift lanes, real-project re-encode proof); what remains is a keyed per-effect parameter map and a settings snapshot pinned at render time. **A render now pins its own settings snapshot**: `crates/or_core/src/render_snapshot.rs` digests the settings a render *resolves* (every omitted field merged over the build's default) rather than the ones the file states, so a moved default is visible as a named per-clip difference — `or project audit --file P [--baseline S.json]` reports 540 clips resolving to one digest and named the single clip an edit moved (`docs/evidence/2026-11-18/render-snapshot.md`). The export path does not yet write its snapshot beside the output. |
| 2 | Adjustment layers and per-pixel matte export | PARTIAL | **adjustment layers have real scope, and the mask now confines the grade**: a clip splits the stack, everything below composites, that picture takes the clip's grade, and the graded picture is the backdrop for everything above — in the packed path and in the NV12 export. `AdjustmentLayer.mask` was missing entirely, so `preview.rs` dropped `clip.mask` and a masked grade covered the whole frame; `mask_coverage_cpu` now mirrors the shader's geometry and `a_masked_adjustment_layer_grades_only_inside_its_shape` holds it down. The dialog end is now covered too: `visual_settings_view` reports the shape, and the inspector explains that on an adjustment layer the mask says where the GRADE applies rather than which part of a picture shows (`an_adjustment_layer_reports_the_mask_that_confines_its_grade`, `an adjustment layer explains what its mask means`). What remains is an alpha channel in the delivered video containers, dragging a mask on the preview instead of typing percentages, and animated masks. Evidence: `docs/evidence/2026-11-16/adjustment-layers.md`, `docs/evidence/2026-11-18/adjustment-layer-mask.md`, `scripts/acceptance_adjustment.py` |
| 3 | Colour grading: curves, wheels, scopes, LUT | EXISTING_GOOD | exposure/temperature/tint/vibrance/hue/vignette/sharpen/posterize, tone curves with a graph per channel, `.cube` tables, three colour wheels **and the three scopes** are done and in the workspace; a parade and false colour remain, and they are additions rather than gaps |
| 4 | Audio graph: buses, routing, metering, reverb/delay, automation | PARTIAL | clip DSP (gate → EQ → compressor), track gain/pan, ducking, **per-track and master peak/RMS metering**, **integrated loudness and a real dBTP true peak** (`docs/evidence/2026-11-17/true-peak.md`), and **clip gain/pan automation** are done; buses, routing, track/master automation and time-based effects are not. **Voice enhancement** (hum notches, de-esser, de-reverb) ships as one stage with CLI, file support and an inspector section (`docs/evidence/2026-11-17/voice-enhance.md`), as shipped DSP rather than a learned model. **Reverb now ships** as a Schroeder–Moorer room (four damped combs, two allpasses, pre-delay scaled by size, feedback derived from the decay) in `ClipDsp` after the echo, with a CLI surface (`--reverb-decay-ms/-mix/-size/-damping`, `--clear-reverb`), an inspector `ROOM` section (off until switched on, mix/decay/size/damping, with a widget lane that applies three times so an untouched section cannot invent a room) and seven audio lanes plus five Dart/widget lanes; a validation bug that only the VERB could find — `is_valid` wrote `<= 100` on fields that are hundredths of a percent, so the defaults were refused — is why its lane goes through `or timeline set-clip-audio` (`docs/evidence/2026-11-18/reverb.md`). Still missing: **named buses and shared sends** (two clips cannot feed one room), chorus, pitch, and an impulse-response mode. A **spectrum analyser** now ships (`docs/evidence/2026-11-18/spectrum-analyser.md`). The automation has no panel editor yet — the CLI and the file carry it |
| 5 | Transition library: movement, light and creative families | PARTIAL | fourteen kinds ship — the creative four (whip pan, light leak, film burn, morph) landed with `TransitionArrival` as a declared contract rather than a second table in the lane (`docs/evidence/2026-11-17/creative-transitions.md`). What remains is image-mask wipes, which need an authored matte, and an animated preview in the picker |
| 6 | Effect library UX (browser, search, categories, presets, favourites) | EXISTING_GOOD | browser, search over tags and summaries, categories, swatches drawn by the export path, saved looks, favourites and recents — all journey-tested (`effect-library.json`, `effect-preset.json`, `effect-favourites.json`) |
| 7 | Code-to-video adapters + linked composition | PARTIAL | the mission's first pillar |
| 8 | Asset library with licences | **PARTIAL** | `crates/or_core/src/asset_catalog.rs`: `AssetEntry` with a decomposed `AssetLicence` (attribution required / commercial use / derivatives / share-alike) rather than a label, an `AssetSource` with author and SHA-256, and an `attribution` line the credits verb is built from. Eight kinds, search by label/summary/tags, a `--commercial` filter, and `or assets list`/`get`/`credits`. What is missing: no download, no storage, no integrity check against the hash, **no project linkage** (credits take ids on the command line), no user-supplied library, and no UI. Evidence: `docs/evidence/2026-11-18/asset-library.md` |
| 9 | Multi-project workspace: tabs, groups, branches, scheduler | PARTIAL | four of the five layers exist: the durable workspace manifest (`crates/or_core/src/workspace.rs`), the verbs that build one — `or workspace group`/`add`/`fork` create folder and record together, and a fork takes a fresh identity plus the initial revision while keeping its content (`ProjectDocument::forked_as`) — `or workspace inspect`/`scan` to read and audit it, per-project runtime isolation that already refuses a command aimed at another instance (`check_project_preconditions` → `ProjectIdMismatch`/`ProjectInstanceMismatch`/revision conflict), and a fair job scheduler with per-owner fairness, priority ordering and `jobs_of_owner` (`docs/evidence/2026-11-17/job-scheduler-fairness.md`) — which the BRIDGE only started using in a later round: every export was submitted as `shared`, so the ordering key had nothing to order with two projects open, and `Status`/`Cancel` checked the request's session rather than the job's recorded owner (`docs/evidence/2026-11-18/export-job-owner.md`). The **runtime session model** now exists too (`crates/or_core/src/workspace_session.rs`): open tabs in order, the active tab, and per-tab playhead/selection/scroll/zoom, with duplicate-tab, dangling-active and bad-playhead rules enforced on both read and write, and a machine-local `session.json` kept separate from the portable manifest so a backup never carries somebody's open tabs (`docs/evidence/2026-11-17/workspace-session.md`). The **GUI half** now exists in part: `apps/or_app/lib/shell/project_tabs.dart` is an immutable tab model (a project is never open twice by id **or** path, closing the active tab activates its neighbour, a drag does not change focus, `unsaved` answers for every tab) behind `project_tab_strip.dart`, and opening a second project now **adds a tab instead of offering to discard the first** — the 15 new Dart lanes include the rewritten journey, which asserts no discard prompt and `closeCalls == 0` (`docs/evidence/2026-11-18/project-tabs.md`). `_activeSession` remains the editor's handle for the tab in front and mirrors it, so the 115 existing reads were not rewritten in the same round. **A workspace can be created by its own verbs**: `or workspace group`/`add`/`fork` on an empty folder create the manifest instead of refusing it, because the writer went through the reader and the only way to start a workspace was to hand-write `workspace.json`; `inspect` and `scan` still refuse a missing manifest, since a reader that invents state reports a folder agreeing with itself (`docs/evidence/2026-11-18/workspace-acceptance.md`). **Two agent processes edit two branches at once and stay independent**: run against a real workspace, `portrait` gained an audio track while `episode-01` gained a video track and the master was untouched — separate files, separate processes, no shared lock (`docs/evidence/2026-11-18/workspace-acceptance.md`). Two GUIs in one process is still unproven. **The Projects screen draws the workspace**: `crates/or_app_bridge/src/api/workspace.rs` exposes groups, projects, lineage and scan findings, and `apps/or_app/lib/screens/workspace_panel.dart` draws them on the Projects screen — with the series root FOUND from the project's own path (`workspaceRootFor` walks up to the nearest `workspace.json`), so a person never has to point at the folder again. Tapping a project opens it through the same recovery path the file dialog uses (`docs/evidence/2026-11-18/workspace-gui.md`). **Restore-on-launch now ships**: `crates/or_app_bridge/src/api/workspace_session.rs` bridges the session model (rebuilding it through its own `open`/`set_view`/`activate` rather than writing JSON), and `apps/or_app/lib/shell/session_restore.dart` keeps the row in `tabs.json` in the app support directory with a `SessionStore` seam for lanes. A remembered tab records a **project id rather than a path**, and a path with no known id is skipped instead of guessed. Restore is automatic because the strip promised persistence, and a save is refused until a restore has FINISHED — two flags, not one, because a save during a pending restore writes the empty row over the one being read (`docs/evidence/2026-11-18/tab-restore.md`). A restored tab's **playhead** is re-applied through the same pending-seek channel an illustration insert uses, guarded to the project instance it was made for and refused past the content end; the SELECTION deliberately is not, because reopening a file with a clip still selected invites an edit against something the person forgot was chosen. Still missing: tab groups in the strip, one row per window (two windows share `tabs.json`), per-tab warm caches (a switch re-fetches), a GPU/memory budget in the scheduler, and a look at the panel inside the real shell (a golden of the panel exists, and it caught two overflows) |

## What is deliberately not claimed

- No row says COMPLETE because a CLI verb exists. Rows marked EXISTING_GOOD all
  have a GUI path and a test named in the feature spec.
- The classification was taken at `7183651c`; each row that moves will change in
  the same commit that moves it.

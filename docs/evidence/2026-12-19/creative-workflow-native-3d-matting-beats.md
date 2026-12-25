# Native 3D scenes, model matting and beat detection

Last reviewed: 2026-12-19

Scope: the native creative-workflow increment built on `599387b8` (with
`430615b7` intact): live `or.scene3d/1` scene clips rendered by OR's wgpu
renderer, model-assisted background removal, beat detection and markers, their
CLI/Assistant surfaces, and the local Cinematic Showcase produced with them.
This receipt records what was verified, the corrections made during the
showcase pass, and what remains open before treating the Assistant-led
definition of done as satisfied.

## What shipped

- **Native 3D scenes.** `crates/or_core/src/scene3d.rs` is the bounded
  `or.scene3d/1` document (camera keyframes with OR easing, sun/environment,
  typed road/car/scenery primitives and relative glTF/GLB model references).
  `MediaSourceRef::Scene3d` stores the document as a project media item and a
  timeline clip references it, so editing the scene updates every clip that uses
  it and preview/export re-render it. `crates/or_render/src/scene3d.rs` is the
  native wgpu renderer (PBR material terms, directional sun + shadow map, sky,
  fog, tonemapping, animated camera/objects, GLB/glTF loading), derived in
  spirit from Three.js PBR/shadow/glTF semantics under MIT with the notice in
  the module header. `or 3d scaffold|validate|preview|add|update`, the 3D panel
  and bridge/web hosts share it. `or.apply_scene3d` and web scene3d endpoints
  add/update the scene source; project schema is 19 (v18 added scene sources,
  v19 added per-clip background removal).
- **Genuine alpha matting.** The existing chroma key remains a colour-distance
  effect. `background_removal` on clip visual settings runs model-assisted
  alpha matting through `or_media::matting` and the shared ONNX Runtime path:
  `u2netp` (U-2-Net small, Apache-2.0 weights, ~4.6 MB) and `isnet-general`
  (IS-Net/DIS, Apache-2.0 weights, ~179 MB), installed as verified models via
  the existing `or_ai` model store. Segmentation proposes the subject, then
  edge pixels are solved with local foreground/background sampling and
  edge-aware guided filtering into straight-alpha RGBA with colour
  decontamination; results are cached per source/frame/model/settings.
  Preview and export call the same path; desktop and served web control the
  host that runs inference. Chroma/key settings remain available separately.
- **Beat detection and markers.** `or_audio::beats` implements Beat This!
  small0 (MIT code/weights; 22.05 kHz mono features, 1500-frame windows,
  parabolic peak placement) as the default detector and keeps an attributed
  adaptation of BananaV's `bv_mixer::beats` low-end flux/autocorrelation
  algorithm (GPL-3.0-or-later) as an explicit comparison. `or timeline
  detect-beats` adds ordinary editable timeline markers; the Beat This! model
  uses the same model store/runtime.
- **Canonical docs** were updated in place: `editing.md`, `effects-audio.md`,
  `preview-playback.md`, `project-lifecycle.md`, `assistant.md`,
  `remote-web-surface.md`, `project-format.md`, the agent-workspace docs and
  `security-licensing.md`; no duplicate feature/spec documents or new Skills.

## Verification receipts

### Automated and CLI checks (2026-12-19)

- `cargo test -p or_core project_document`: 54 passed; `or_core` scene3d
  tests passed.
- `cargo test -p or_media --lib`: 56 passed.
- `cargo test -p or_ai --lib`: 24 passed.
- `cargo test -p or_audio beats`: 2 passed.
- `cargo test -p or_render --lib text`: 15 passed (including the new
  background-encloses-glyphs regression test);
  `cargo test -p or_render --test scene3d_gate`: 1 passed.
- `cargo build -p or_cli --release` and
  `flutter build linux --release` both succeed with the new code.
- Real track `3-strikes-tennor-jr.m4a` (175.960816 s): Beat This! reports 228
  beats at 80.5 BPM and 57 downbeats in 1.665 s; the BananaV comparison reports
  288 beats at 107.3 BPM with no downbeats in ~52 ms. The project uses Beat
  This! and contains 228 markers (`Beat N` / `downbeat`) across 10 tracks.

### Showcase render and project (local review only)

- `Showcase.orproj`: schema 19, 1920×1080, 30 fps, 186 s, 77 clips on 10
  tracks (8 video scene clips, 40 matted/rotated/animated OIIA cat clips, 4
  overlay clips, 3 text clips, 18 caption clips, 2 audio clips, 1 dark plate),
  228 beat markers. Every caption line is three words or fewer; the opening
  and end cards use the OR icon, `OPENCUT REINFORCED`, and
  `github.com/huou07/Opencut-Reinforced`.
- Final export by OR (quality profile, 5580 frames): 1920×1080 H.264 + AAC
  48 kHz stereo, 186.005 s, 205,507,130 bytes, mean volume −11.5 dB / max
  0.0 dB; export wall time **806 s**; SHA-256
  `dfbbc1bf88eb6382feb91fb0c7ad81829bfbdc91594d6461d6e97b3d0d1e9f96`.
- Frame review of 24 frames across the timeline: red sports-car `.glb` on a
  perspective road with lane markings, trees/buildings/mountains, sunset sun and
  shadows; deliberate side-on to perspective-3D camera reveal and orbit; OIIA cat
  genuinely cut out (clean white fur/body alpha over the scene, no green fringe)
  and scaled/rotated/composited over the race frames; chroma-key comparison
  clip; real Assistant UI capture; captions; end card. The first two full
  exports were archived under `evidence/run1/` and `evidence/run2/` while
  correcting layout (transparent icon at correct aspect and vertical placement,
  uncropped real UI capture, cat scale/placement kept inside the frame, brighter
  scene fill light, caption background box aligned around glyphs).

## Remaining open / honest limits

- **Assistant-led definition of done is not yet satisfied.** The showcase
  project was assembled during this pass with the CLI (the coding agent built
  the timeline) to exercise and verify the product capabilities; the real
  Assistant UI capture in the video records only the prompt-entry interaction,
  not an autonomous Assistant run that built the project. The retained-run
  protocol (observe the Assistant build a fresh project, archive its transcript
  and errors, fix defects, rerun) still has to be performed before claiming
  that DoD.
- **Desktop and web UI live parity** for the new scene/matting/beat controls
  was compiled and covered by bridge/wiring tests, but the final showcase was
  not driven end-to-end through both UIs in this pass.
- **Matting temporal stability**: the implementation is per-frame segmentation
  plus guided edge matte with caching (repeated frames reuse results); there is
  no optical-flow/temporal propagation, so a moving camera can still show
  per-frame edge variation. Fine fur transparency is limited by the 320 px
  `u2netp` working size; `isnet-general` is available for difficult edges.
- **3D content** is a stylized low-poly CC0 car GLB + procedural road/scenery;
  car paint is recoloured at load, textures/shadows are basic compared with a
  full DCC renderer, and scene authoring UI is functional rather than a full 3D
  editor.
- **Beat sync** uses markers generated from the real track and hand-placed
  clip boundaries/transitions at beat positions; automatic beat snapping/trims
  and scene ducking remain manual (`editing.md`/`assistant.md` Deferred notes).
- **Assets**: the music and OIIA cat rights are not cleared; both are
  local-review-only per `assets/PROVENANCE.md`, together with the transparent
  OR icon derivative and the CC0 car. Models are host-installed through the
  verified model store, not bundled.
- **Performance**: full 1080p quality export took ~13 minutes for 5580 frames
  on this host (h264_vaapi); 3D preview frames were ~174–286 ms at 1080p;
  matting caches per frame. There is no dedicated GPU acceleration for matting
  yet (CPU ONNX Runtime, two intra-op threads).

## Deliverables

Local review folder: `/home/huou07/or-demo/cinematic-showcase-2026-12-19/`
(project, scenes, car GLB, raw/prepared assets, `assets/PROVENANCE.md`, final
MP4, `evidence/` with previews, frames, run1/run2 archives and export logs).

# Architecture Decision Records

These records capture decisions that are difficult to reverse. They supplement
the machine execution plan; they do not replace `docs/archive/execution/PLAN.json`,
`STATE.json`, or the permanent invariants.

## Records

- [0001 — Control and realtime planes](0001-control-and-realtime-planes.md)
- [0002 — wgpu render spine and native interop](0002-wgpu-render-spine-and-native-interop.md)
- [0003 — Frame memory domain and ownership](0003-frame-memory-domain-and-ownership.md)
- [0004 — Runtime capabilities and provider selection](0004-runtime-capabilities-and-provider-selection.md)
- [0005 — AI provider boundary](0005-ai-provider-boundary.md)
- [0006 — Autonomous agent execution contract](0006-autonomous-agent-execution-contract.md)
- [0007 — Declarative MotionScene and procedural isolation](0007-declarative-motion-scenes-and-procedural-isolation.md)
- [0008 — Product acceptance and execution quality](0008-product-acceptance-and-execution-quality.md)
- [0009 — Assistant panel and external harness boundary](0009-assistant-panel-and-harness-boundary.md)
- [0010 — Motion assets, parameterised scenes and a reusable library](0010-motion-assets-and-reusable-library.md) (Implemented; live MotionClip deferred)
- [0011 — A Linux delivery encoder for MP4 export](0011-linux-delivery-encoder.md) (Accepted; x264 in the Linux build only)
- [0012 — Scene typography, schema version 2 and explicit text boxes](0012-scene-typography-schema-v2.md) (Implemented; version 1 stays readable)
- [0013 — Scene shape style, schema version 3 (rounded corners and gradients)](0013-scene-shape-style-schema-v3.md) (Implemented; versions 1 and 2 stay readable)
- [0014 — Custom easing curves in the scene schema](0014-motion-easing-curves.md) (Implemented; versions 1–3 stay readable)
- [0015 — Export frame handoff, hardware colour conversion and zero-copy](0015-export-frame-handoff-and-hardware-colour.md) (Implemented — option 1 landed 2026-10-27; options 2 and 3 refused)
- [0016 — Compositing primitives belong on the layer, not in the effect stack](0016-compositing-primitives-on-the-layer-uniform.md) (Implemented 2026-11-15: blend modes, masks and chroma key are layer properties; the stack stays colour transforms)
- [0017 — A vector path node, and schema version 5](0017-a-vector-path-node-and-schema-version-5.md) (Implemented 2026-11-26: an SVG imports as editable geometry; versions 1–4 stay readable)
- [0018 — A shutter integrates in the compositor's space, premultiplied](0018-integrating-a-frame-in-the-compositors-space.md) (Implemented 2026-11-26: the sequence shutter averages samples premultiplied and in the renderer's encoded space; preview and export share one integration)
- [0019 — Per-keyframe easing, and schema version 6](0019-per-keyframe-easing-and-schema-version-6.md) (Implemented 2026-11-28: a keyframe carries the curve that governs the segment starting at it; versions 1–5 stay readable)
- [0020 — A Lottie becomes a scene, not a rendered video](0020-a-lottie-becomes-a-scene-rather-than-a-video.md) (Implemented 2026-11-28: a Lottie or dotLottie imports as editable shapes and tracks; `dotlottie-rs` and its `thorvg` rasteriser are refused)
- [0021 — A grade drawn on the device, and the backdrop stays there](0021-a-grade-drawn-on-the-device.md) (Implemented 2026-11-28: a pointwise adjustment layer is graded by a fragment shader between two pooled targets, byte-identical to the CPU stack; 4.73 ms against 47.36 ms at 1080p)
- [0022 — An effect row is a keyed map, and the project format is version 14](0022-an-effect-row-is-a-keyed-map.md) (Implemented 2026-11-28: an effect stores its controls under the names its schema publishes, a neutral control is omitted, an unknown one reads as a newer writer, and version 13 files still open)
- [0023 — Two rows are BLOCKED, not missing](0023-two-rows-blocked-on-a-decision.md) (Accepted 2026-11-29: Rive and the native plugin host were declined in writing rather than left unfinished, so both rows are BLOCKED with the reason and the reopening condition recorded)
- [0024 — A sequence is edited through the timeline's own verbs](0024-a-sequence-is-edited-through-the-timelines-own-verbs.md) (Accepted 2026-11-29: one scoped verb runs the timeline's own commands against a held sequence, so the rules are never copied)
- [0025 — Rive arrives through the official runtime, as an optional companion](0025-rive-through-the-official-runtime-as-a-companion.md) (Accepted 2026-11-29: the owner took the decision ADR 0023 was waiting for; `rive-runtime` is MIT and builds on Debian, and Rive stays a companion so OR starts without it)
- [0026 — A Rive in a scene is a frame sequence, not a player](0026-a-rive-in-a-scene-is-a-frame-sequence.md) (Accepted 2026-12-01: the companion's frames are sampled by scene time, so a scene needs no runtime and OR still starts without Rive; a new node kind was rejected because a sequence draws a picture, not a different kind of thing)

- [0027 — A remote browser is a second view, not a second editor](0027-a-remote-browser-is-a-second-view-not-a-second-editor.md) (Accepted 2026-12-08: the embedded server dispatches the application's own envelopes into the shared live host, so a browser and the window share one session, one undo history and one revision; the page is hand-written and served from the binary, media is byte-ranged from the host and preview frames are relayed by the bridge, and there is no auth because the surface is opt-in and local-first)

- [0028 — Export GPU handoff stays host-mapped; DMA-BUF zero-copy deferred](0028-export-gpu-handoff-stays-host-mapped.md) (Accepted 2026-12-26: resolve+VAAPI upload is 73–86 % of the 1080p wall time, but wgpu 25 has no DMA-BUF export API and iHD/ANV modifier+fence risk stays off the main path; host-mapped GPU NV12/YUV10 conversion and queued readback remain)
- [0029 — Static OS adapter seams: `or_platform` + `or_os_adapter_deb_x86`](0029-static-os-adapter-seams.md) (Accepted 2026-12-26: contract crate + static Debian x86_64 adapter at the composition root; no dynamic plugin; new `#[cfg(target_os)]`/`LD_LIBRARY_PATH` restricted by an only-shrinking allowlist)

All records are architecture intent. A later implementation checkpoint must
provide its own dependency, platform, licensing, test, and migration evidence.

One decision, one number. `0015` was written on 2026-10-27 as `0011` and
renumbered on 2026-11-12 because a second record took `0011` in the meantime;
the number that keeps code references resolving stays with the Linux encoder.

Status is part of a record, not a formality. [0006](0006-autonomous-agent-execution-contract.md)
is marked **Superseded in part** because its mechanism — the checkpoint graph and
the supervisor — was paused on 2026-10-14 and archived. Its reasoning still
applies; its machinery does not run. Read the record before reintroducing
anything it describes.

# Feature — Preview and Playback

Last reviewed: 2026-12-19

Scope: the viewer and transport — seek, scrub, play/pause, frame step, and the
timing contract they obey.

## Timing contract

- `ProjectTimeline.sequence_frame_rate` is optional and explicit: one exact
  rational rate in frames per second. No project and no active source supplies an
  implicit default.
- Play and frame step stay unavailable until a sequence rate is set through the
  validated project setting command.
- The timeline content end is half-open and includes audio-only duration. An
  empty timeline has no playable frames. Playback does not loop; pressing play
  with the playhead already at the content end replays from zero, the way a
  familiar player behaves.
- An optional project canvas (`width` × `height`, both even) fixes the
  composition shape and is what preview and export draw. Without one, the first
  video clip decides the shape. Setting or clearing the canvas is an undoable
  command (`timeline.sequence.set_canvas`), never a view-only preference.
- Playback speed is an exact rational applied to elapsed time: 0.25×, 0.5×,
  0.75×, 1×, 1.5× or 2×. Audio plays at every one of them and keeps its pitch:
  the mixer stretches the programme instead of resampling it.
  The choice is transport state and does not mutate the project.
- Seek and scrub preserve the requested exact rational time; display labels may
  convert to floating point for formatting only.
- Playback, seek, scrub, frame step, buffering and dropped frames never mutate the
  project or increment `ProjectRevision`.

## Transport surface

Fit / 25% / 50% / 100% / 200% zoom from the viewer header and full-screen controls;
zoom scales presentation only and never changes the project, revision or frame
request; exact seek, scrubbing on ruler and lanes,
play/pause, previous/next frame, ±5 s jump (`[` and `]`), 0.25×–2× speed,
timecode, and direct viewer manipulation (transform) where the inspector exposes
it. The viewer header carries the canvas menu, and full screen carries the same
transport plus a scrub bar, elapsed/total time and the canvas menu; its controls
fade while watching and return on pointer movement or any transport key.
`Space` plays or pauses, `←`/`→` seek ±1 s, `Shift+←`/`Shift+→` step a frame and
`Esc` exits full screen.

## Runtime behaviour

Decode and presentation are bounded and cancel-aware: a newer request replaces an
obsolete one, a backward request seeks, and an explicit seek starts a fresh
generation. Frames from a stale revision or generation are rejected. See
[architecture/realtime-plane.md](../architecture/realtime-plane.md).

The picture reaches the panel through a native pixel-buffer texture, so the
adapter's lifetime is part of the contract: on Linux the plugin keeps its state
on the engine's binary messenger, because a registrar-anchored state is torn down
as soon as the generated registrant returns and the panel then reads
`Viewer texture unavailable` for the whole session. Measured and fixed
2026-11-14 — [evidence](../evidence/2026-11-14/linux-viewer-texture-lifetime.md).

## Native 3D layers and matting in the shared renderer (2026-12-19)

A `MediaSourceRef::Scene3d` clip is rendered live by `or_render::scene3d` at the
exact clip time: camera keyframes/easing, sun/sky/fog lighting, shadow map, PBR
mesh shading, native `.glb` geometry/textures and built-in road/car/scenery
assemblies. Preview and export call the same native renderer (preview PNG and
frame composition both use it), so the viewer's 3D picture is the real renderer's
output rather than a schematic, and a failed scene/model render is surfaced as an
error. The project directory is the model base directory; relative paths are
bounded and model/texture decoding is validated in core. Background removal uses
the same per-frame matting checkpoint in preview and export and is cached by
source URI, decoded-frame content fingerprint, size, settings and the installed
model file stamp; identical frames (stills, holds, repeated GIF frames) skip
neighbour inference, and a coarse block-motion temporal pass warps adjacent
source frames to stabilise edge alpha without changing static frames. The
timeline's shape, transforms and compositing stay the same shared wgpu path.
On Linux the pixel-buffer viewer texture plugin sets a `GError` on every `FALSE`
return (a silent `FALSE` crashed the raster thread dereferencing a null
`GError->message` when a preview update arrived before a frame was ready) and
re-serves its last retained frame when a later update is not ready yet. Read-only
expectations: preview never mutates the project and preview/export parity is
covered by the lane tests and measured frames.

## Runtime memory, decoder sessions and 3D preview targets (2026-12-28)

- **Decoders charge their own pictures.** A frame-threaded FFmpeg video decoder
  keeps a picture per worker thread plus its delay/reference pictures outside
  every `VideoFrame` the crate returns. The decode budget (`MACHINE_DECODE_BYTES`,
  256 MiB) used to count only the returned frames, so 32 ffv1 + 8 h264 preview
  threads sat at ~1.4 GB anonymous with the budget mostly free. Each
  `VideoDecodeSession` now takes a byte-only lease (`ResourceBudget::try_acquire_bytes`,
  no in-flight frame slot) for `frame_thread_picture_bytes(width, height, format,
  threads, delay, references)` when it opens, and drops it with the session.
- **Idle sessions are evicted by the budget.** Before opening a new decoder the
  preview runtime retires the least-recently-used cached sessions until the
  remaining pools fit the budget (keeping the two hot layers). Preview play
  `Features clone` dropped from 48 to 24 `av:*` threads and peak RSS from
  1234 MB to ~1040 MB; `One final showcase` from 1223 MB to ~970 MB (median of
  the same 30 s play + 40-point scrub on Xvfb, release build).
- **Pause releases GPU frame targets.** `PreviewRuntime::pause` (when it really
  stopped playback) invalidates the in-flight generation, takes the render lock
  and calls `RenderDevice::release_frame_pools` (compositor pool + 3D target
  sets), keeping content caches (meshes, parsed scenes). On `One final showcase`
  GEM idle/play/after-stop went 170/219/332 MB (Round 1) → 138/187/236 MB.
- **3D preview targets.** `Scene3dTargets` keeps one pooled set per key
  (`SCENE3D_TARGET_CACHE_MAX_SETS = 1`, was 2). The zero-copy texture sink
  (interactive preview) skips the CPU readback buffer; the shadow map stays
  bound for the main pass. The render device requests
  `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` when the adapter advertises it, so
  desktop preview uses 2x MSAA (half the MSAA colour/depth attachments) while
  export stays at 4x; adapters without the feature keep 4x preview. `.orproj`
  format and the exported picture are unchanged.

## Evidence

The desktop path is exercised by the semantic UI harness (`scripts/or_ui.py`) and
by packaged-build journeys; release-mode pacing is recorded from the app itself
(`OR_PACING_LOG`) against the 16.68 ms budget. Debug-lane pacing is a measurement,
not a performance claim.

Measured 2026-10-29 (`playback-pacing`, Debug lane, 720p30 on the local Mac):
153 presented frames over 5.1 s — 29.9 fps, engine build p95 0.43 ms, frame span
p95 0.56 ms, gap p95 33.33 ms (vsync spacing) with a 50 ms worst gap. The build
and span stay two orders of magnitude under the budget, so pacing there is owned
by presentation, not by Flutter work.

Measured 2026-10-29 (`editor-frames`, Debug lane, 30 fps sequence): editor-open,
audio-panel and text-panel each presented 90-91 frames at 30.0 fps with UI
build p95 0.21-0.25 ms, frame span p95 0.32-0.37 ms and vsync gap p95 33.33 ms,
so the editor's own widget work stays under half a millisecond per frame.

### The scopes count in bands, not in one pass

The three scopes beside the viewer are computed from the finished frame — a
histogram, a waveform and a vectorscope, one walk over every visible pixel. That
walk used to be one thread, and it was not free: `OR_RENDER_TRACE=1` on the
Debian host at 1280×720 put 7.5–8.4 ms of a 41.7 ms frame period inside
`preview_scopes`, a fifth of the budget for a panel the viewer draws beside the
picture.

The rows are now split into up to eight bands, each counting into its own
histograms, and the histograms are summed. A scope is a bag of counts, so which
thread counted a pixel cannot be observed — the lane
`a_banded_measurement_is_the_serial_measurement` compares the banded measurement
against a serial reference at four frame sizes, and
`every_band_boundary_lands_inside_the_frame` pins the partition at heights that do
not divide evenly. The two integer divisions a pixel used to pay (the reduced-grid
waveform column and the vectorscope cell) are tables now, and the lane
`the_lookup_tables_are_the_formulas_they_replaced` walks their whole domain rather
than hoping random pixels visit every entry.

Measured on the Debian host: `preview_scopes` 7.5–8.4 → 2.7–2.8 ms, preview seek
mean 63.5 → 44.8 ms, scrub mean 29.4 → 23.5 ms, with pacing unchanged (0 dropped
frames, 23.8–24.0 fps on a 24 fps sequence).

The band count is a measured saturation like the renderer's blur cap: eight
workers left more than half a 20-core host's cores idle, and sixteen moved the
walk from a median 2.28/2.19 ms to 1.77/1.90 at 1280×720. The lane now asserts
the shipped constant instead of repeating its literal, so the two cannot drift
apart.

### A scrub seeks; playback walks

A forward jump used to decode every frame between where the playhead was and
where it was going: the video session treated only a target EARLIER than the last
request as a discontinuity, so a five-second jump decoded all 120 frames at 24 fps
— 143 ms of work to present one picture, and minutes on a long recording.
Playback never asks for that, which is why nothing in the product noticed;
dragging the playhead forward is the gesture that does.

The fix decides from the stream's own declared frame rate, before decoding
anything: a jump spanning more than twelve frames seeks instead of walking. The
number twelve is measured — a seek costs 42.8 ms on a source whose keyframes are
far apart and 10.3 ms on one that puts them every second, against about 1.0 ms
per walked frame — and it is a starting point, not a verdict, because a seek
skips only to the keyframe at or BEFORE its target. On this repository's
six-second fixture, whose 144 frames share one keyframe, a five-second seek still
decoded 122 of the frames it was meant to skip. The session therefore remembers
what its last seek still had to walk and raises its own limit by that much, so a
sparse source stops paying for seeks that save nothing while a dense one keeps
taking them. One-frame steps — everything playback asks for — never reach the
limit in the first place.

### The sound is stretched, not resampled

Speed used to silence the audio, because the mixer rendered only at 1× and this
product refuses to ship pitched audio: a resampled voice at 0.5× is a different
person. Both menus said so, and the sentence was the honest description of a
limitation.

The limitation is gone. `or_audio::TimeStretcher` is a WSOLA stretcher: grains of
the programme are overlap-added at a fixed synthesis hop while their analysis
position advances faster or slower than the output, and each grain is placed by
searching a few milliseconds around its ideal position for the one that best
continues the grain before it. That search is what keeps the waveform coherent —
a plain overlap-add at a moved position sounds hollow, because it sums grains
that are out of phase.

The ratio is applied to the ANALYSIS hop only, so the harmonic spacing survives
and only the duration changes. Four numbers carry the design:

| number | value | why |
|---|---|---|
| grain | 42.7 ms | long enough to hold several periods of a low voice, short enough to follow a consonant |
| synthesis hop | a quarter grain | four Hann windows at that spacing sum to a constant, so the level cannot pulse at the grain rate |
| search reach | 5.3 ms | keeps 100 Hz and above to within 0.1 %; below that the aligner locks onto a harmonic (80 Hz measures 86.5 Hz) |
| passthrough at 1× | byte-for-byte copy | the unmodified path is what every other lane measures |

The clock had to learn the same fact. `AudioClockMessage` counts PROGRAMME
frames — a 44.1 kHz card is served through a resampler placed downstream of the
count, so a second of card time still counts 48 000 — and at a speed other than 1×
a second of counted time carries `speed` seconds of timeline; measured on this
host's device, 48 129 counted frames at 2× reported
2.0054 s of timeline. A clock that converted as if the speed were one would drive
the playhead at 1× while the sound ran at 2×, and the picture would fall a second
behind per second.

A stretcher holds back its last grain plus the search reach, because a grain with
nothing after it cannot be aligned. The producer therefore feeds it silence at the
end of the programme rather than simply stopping: measured through the preview's
own 250 ms block, three seconds at 0.5× delivered 283 648 of the 288 000 frames it
owed, so the last 90 ms were being dropped.

The device ring is 250 ms, and so is one programme block — but a slowed block is
larger than the ring it must fit into. At 0.5× one 12 000-frame block becomes
19 456 device frames, so the producer pushes its output in pieces sized to the
ring rather than as one block: requiring the whole block to fit at once could
never succeed and spun for the rest of the programme.

A speed change closes the mixer and the next prepared tick reopens it, because a
stretcher belongs to one speed: its analysis hop IS the speed, so its grains
cannot be carried across a change. Reopening happens on the prepared path rather
than in `set_speed` on purpose — opening a device can take up to its five-second
startup budget, and measured on this host that timeout alone carried the playhead
to the end of the programme.

Pacing was measured at the new speeds rather than assumed. On the Debian host at
1280×720 24 fps, 0.5× presented 36 of 36 expected frames and 2× 70 of 71, with no
dropped frames and no late ticks at either — the benchmark takes
`OR_PREVIEW_BENCH_SPEED` and re-reads its origin after the speed change, because a
speed change pauses and resumes and an origin read before one shows up as a
constant offset that reads exactly like drift.

### A mixer failure names what a person can do

The engine's audio failures used to travel as a bare string: whatever the decoder
or the allocator said at the moment it gave up, folded into the snapshot and shown
under the picture. `audio output failed: No such file or directory` is the shape it
took most often — true, and about the wrong thing.

A failure is now a record with a KIND, and there are three: a clip's audio could
not be read (`AUDIO_SOURCE_UNREADABLE`), the output device went away
(`AUDIO_OUTPUT_UNAVAILABLE`), or this build could not produce the next block
(`AUDIO_PLAYBACK_FAILED`). Each has one sentence, and each sentence names a move:
relink the clip, choose another output, or play on without sound. The engine's own
words are kept as a detail for a bug report and never become the sentence.

The kind travels with the failure rather than being re-derived where it is shown,
so the code and the sentence cannot disagree — and a path that only wants the
detail (the export's own error text) reads the same record.

### A missing file is a sentence, not a decoder's log line

A clip whose file has been deleted used to make the viewer banner say
`FFmpeg operation failed: No such file or directory`. Every word of that is true
and none of it helps: it names the tool that noticed the problem instead of the
file that has one, and it says nothing about what to do.

Two fixes, and the second is why the first could not work alone. The decoder now
answers `SourceMissing` — asked before the demuxer, because FFmpeg reports "no
such file" and "this is not video" as the same class of failure — so the bridge
can tell `MEDIA_SOURCE_MISSING` ("Relink the source to point at it again") from
`MEDIA_DECODE_FAILED` ("Replace the clip or choose the file again"). The banner
then asks a table keyed by CODE, where it used to print `errorMessage` verbatim
and never look at `errorCode` at all.

A superseded request raises no banner either. Dragging the playhead replaces its
own requests, so the previous one is cancelled every time; reporting that as a
failure would flash a red line under the picture on every gesture and teach a
person to ignore it.

## Known gaps

No hardware decode path is approved; 1080p software decode is the current path.
Presented-frame (vsync/compositor) budgeting is measured only through the app's
own pacing log, not a dedicated gate.

## Related

- [editing.md](editing.md)
- [specs/features/preview-playback/spec.md](../specs/features/preview-playback/spec.md) — the normative contract this document describes
- [architecture/realtime-plane.md](../architecture/realtime-plane.md)
- [operations/local-macos.md](../operations/local-macos.md) — how to measure

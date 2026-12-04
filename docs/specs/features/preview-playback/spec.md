# Specification — Preview and playback

Status: READY
Last reviewed: 2026-11-27

Scope: the transport contract (what may be played, seeked and scrubbed), the
canvas and sequence-rate rules, and the latency/lifetime requirements of the
preview path. Compositing is in [components/renderer](../../components/renderer/spec.md);
decode generations and cancellation are in [components/decoder](../../components/decoder/spec.md).

Owning documents: [features/preview-playback.md](../../../features/preview-playback.md),
[architecture/realtime-plane.md](../../../architecture/realtime-plane.md).
Implementation: `crates/or_app_bridge/src/preview.rs`,
`crates/or_render/`, `crates/or_audio/`, `apps/or_app/lib/`.

## Purpose

Playback is the only continuous real-time surface in the product. It must show the
edit that was committed, at the requested exact time, without ever changing the
project, and it must degrade predictably on a slow host instead of drifting or
deadlocking.

## User-visible behaviour

- Play starts from the playhead and advances at the sequence rate; pressing play
  at the content end replays from zero. Playback does not loop.
- Scrubbing on the ruler or lanes moves the picture to the requested time; the
  requested time is preserved exactly, not rounded to the nearest frame.
- Frame step moves one frame at a time. `Space` plays/pauses, `←`/`→` seek ±1 s,
  `Shift+←`/`Shift+→` step a frame, `Esc` exits full screen.
- Speed is chosen from 0.25×, 0.5×, 0.75×, 1×, 1.5×, 2×. At any speed other than
  1× the audio is silent, and the menu says so.
- Zoom (fit, 25, 50, 100, 200 %) and the full-screen transport change nothing in
  the project.
- A timeline with no sequence frame rate cannot play and does not silently invent
  one.

## Requirements

- **R1** `ProjectTimeline.sequence_frame_rate` is optional and exact: one rational
  rate in fps. There MUST be no implicit default derived from the project, the
  active source or the first clip.
- **R2** Play and frame step MUST be unavailable until a sequence rate is set
  through the validated project setting command.
- **R3** The content end is half-open and includes audio-only duration. An empty
  timeline has no playable frames.
- **R4** Playback MUST NOT loop. Playing from the content end MUST restart at
  zero.
- **R5** The optional project canvas (`width`×`height`, both even) fixes the shape
  preview and export draw. Without one, the first video clip decides. Setting or
  clearing it MUST be the undoable command `timeline.sequence.set_canvas`, never a
  view-only preference.
- **R6** Playback speed is an exact rational applied to elapsed time and is
  transport state: it MUST NOT mutate the project. Audio MUST be played at every
  speed the transport offers, and it MUST keep its PITCH: the mixer stretches the
  programme instead of resampling it, because a resampled voice at 0.5× is a
  different person and this product refuses to ship that. A stretcher belongs to
  one speed, so a speed change closes the mixer and the next prepared tick
  reopens it at the new rate — never a silent preview, and never a mixer whose
  grains were computed for a different analysis hop. The audio clock MUST carry
  the speed: it counts PROGRAMME frames regardless of the card's rate (a 44.1 kHz
  device is served through a resampler placed DOWNSTREAM of the count), and at a
  speed other than 1× a second of counted time is `speed` seconds of timeline, so
  a clock that converted as if
  the speed were one would drive the playhead at 1× while the sound ran at the
  chosen rate. The stretcher holds back the last grain plus its search reach,
  because a grain with nothing after it cannot be aligned, so a producer that
  stops at the end of the programme MUST flush the tail through silence rather
  than leaving it unheard. The output MUST be pushed in pieces the device ring can
  hold rather than as one whole block: a slow speed makes one programme block
  LARGER than the ring — measured at the shipped sizes, one 12 000-frame block at
  0.5× is 19 456 device frames against a 12 000-frame ring — so a producer that
  requires the whole block to fit at once can never succeed and spins for the rest
  of the programme.
- **R7** Seek and scrub MUST preserve the requested exact rational time; floating
  point is for label formatting only.
- **R8** Playback, seek, scrub, frame step, buffering and dropped frames MUST NOT
  mutate the project or increment `ProjectRevision`.
- **R9** Decode and presentation are bounded and cancel-aware: a newer request
  replaces an obsolete one, a backward request seeks, an explicit seek starts a
  fresh generation, and frames from a stale revision or generation are rejected.
- **R10** The viewer MUST present frames in a bounded pixel-buffer texture; frame
  bytes and GPU handles MUST NOT cross into Dart (see
  [architecture/spec.md](../../architecture/spec.md) R13/R14). A host whose
  native texture adapter is registered MUST keep that registration for the life
  of the engine's messenger: a plugin that anchors its state to the
  `FlPluginRegistrar` loses both the texture and its channel handler as soon as
  `fl_register_plugins` returns, because the generated registrant holds that
  registrar in a `g_autoptr`. The panel MUST NOT report a missing picture as an
  idle viewer.
- **R11** Transport controls MUST be identical in the viewer header and in full
  screen, and MUST be reachable by keyboard.
- **R12** At 30 fps the transport MUST hold the sequence rate on every release
  host; the acceptable tail is defined by the pacing requirement below, not by a
  frame count alone.

## Data model and invariants

- The frame request is `(project id, instance id, revision, generation, exact
  time)`; a frame is valid only for the generation and revision that produced it.
- The playhead is presentation state and is never persisted in the project.
- Sequence rate and canvas are project state and are undoable.
- Audio and video may request different time ranges while sharing one clock; a
  clock message naming a different project or revision is rejected.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_app_bridge::preview` | request lifetime, generation tracking, frame publication |
| `or_render` | compositing a snapshot into a frame at the requested size |
| `or_audio` | device-neutral bounded buffer, exact master clock, video pacing decision |
| Flutter viewer | presentation, controls, transport state (speed, zoom, full screen) |

## Errors, cancellation and recovery

- A superseded request MUST be dropped without error, and MUST NOT be reported as
  a failure.
- A backward seek MUST be served by seeking rather than by decoding forward.
- When audio underruns, the callback emits silence and still advances device time;
  playback MUST NOT stall.
- A missing sequence rate MUST produce an actionable state, not an empty viewer.

## Performance and resources

Measurements are recorded in
[reference/performance/2026-11-11-webm-writer.md](../../../reference/performance/2026-11-11-webm-writer.md)
under "Preview and audio at this revision"; the requirement is stated here and
the numbers there are the current basis, not a permanent target.

- **P1** Frame pacing on the reference 1920×1080 30 fps workload at a release
  build MUST NOT fall below the sequence rate in a steady-state run of at least
  300 frames, and the frame-interval p95 MUST stay within one frame period plus
  the recorded tolerance. Measured basis at `d2338eba`: presented 29.98/29.99/30.00
  fps on macOS/Debian/Windows; tick p95 8.2–10.6 ms macOS, 16.6–21.4 ms Debian,
  21.8–28.0 ms Windows against a 33.33 ms frame period. Pacing MUST also be
  measured at a speed other than 1×, because a speed change can move the playhead
  and a benchmark that reads its origin before one cannot tell a late preview from
  a correct one: measured on the Debian host at 1280×720 24 fps with
  `OR_PREVIEW_BENCH_SPEED`, 0.5× presented **36 of 36** expected frames and 2×
  **70 of 71**, with **0 dropped** and **0 late ticks** at both.
- **P2** Seek latency (p50) on the same workload MUST be recorded per host and MUST
  NOT regress beyond the recorded spread without a named cause. Measured basis:
  27.1 ms macOS, 60.5 ms Debian, 129.1 ms Windows; scrub p50 11.3/28.8/73.4 ms.
- **P3** The largest single preview stage on any host MUST be identified in a
  trace before that stage is optimised: on Windows the dominant cost is
  `decoder_frame` after a cold seek (mean 10.43 ms, p99 69.13 ms, max 109.76 ms),
  not the publish or readback path (2.17 ms publish, 2.71 ms `rb_repack`).
- **P4** The runtime MUST stay inside its bounded queues and frame budget; an
  unbounded queue is a defect, not a tuning choice.
- **P5** A per-frame statistic the viewer computes after the picture is finished
  MUST be measured before it is optimised, and the measurement MUST name the
  stage. The three colour scopes are the case this states: they walk every
  visible pixel of every presented frame, and on the Debian host the combined
  publish stage measured 8.1–8.9 ms of a 41.7 ms frame period at 1280x720, with
  `OR_RENDER_TRACE=1` attributing 7.5–8.4 ms of it to `preview_scopes`. A scope is
  a bag of counts, so splitting the rows across threads MUST produce exactly the
  counts one thread produces — the histograms are summed, and the lane
  `a_banded_measurement_is_the_serial_measurement` compares the two over four
  frame sizes.
- **P6** A seek MUST be judged by where it lands, not only by where it is sent:
  the decoder skips to the keyframe at or before the requested time, so on a
  source with few keyframes a seek still decodes most of the span it was asked
  to skip. A forward jump MUST therefore seek instead of decoding every frame in
  between once it is long enough to repay a seek, and it MUST stop seeking when
  the last seek proved that walking is cheaper here. The break-even is measured,
  not assumed: on the Debian host a backward seek costs 42.8 ms on
  `long720_h264_aac.mp4` (one keyframe per 144 frames) and 10.3 ms on a dense-GOP
  rendering of the same content, against ~1.0 ms for a walked frame. Sequential
  playback MUST NOT seek — a one-frame step is never a jump.
- Measurement discipline: a pacing claim names the build lane (release vs debug),
  the host, the fixture and the aggregation. Debug-lane pacing is a measurement,
  not a performance claim.

## Cross-platform behaviour

- All three release hosts hold the sequence rate, but the tail differs materially:
  the Windows seek and scrub path is several times slower than macOS because of
  cold-seek decode. A Windows preview complaint MUST be investigated as decode,
  not as publish.
- macOS readback is cheaper than Windows for the same size (`rb_alloc` 0.013 ms vs
  1.06 ms; `rb_repack` 0.85 ms vs 2.71 ms). Requirements are stated for the
  sequence rate, not for a per-stage path.
- Android preview is a separate software path with SAF descriptors and no audio
  output; it is not a release target, so Android playback is `UNVERIFIED`.

## Acceptance criteria

- **AC1** With no sequence rate set, play and frame step are unavailable and name
  the missing setting.
- **AC2** Setting a rate enables play; the command appears in history and in the
  revision.
- **AC3** Playing at the content end restarts from zero and does not loop.
- **AC4** A scrub to an exact rational time presents the frame at that time, not the
  nearest frame boundary.
- **AC5** Playback, scrub, seek and frame step leave the revision unchanged.
- **R7** A mixer failure MUST say which of the three things happened, in words a
  person can act on: a clip's audio could not be read (`AUDIO_SOURCE_UNREADABLE`),
  the output device went away (`AUDIO_OUTPUT_UNAVAILABLE`), or this build could
  not produce the block (`AUDIO_PLAYBACK_FAILED`). The engine's own words are
  kept as a DETAIL for a bug report and MUST NOT be the sentence: the viewer used
  to show `audio output failed: …` because the failure was stored as a string the
  moment it happened and folded into the snapshot verbatim. The kind travels with
  the failure rather than being re-derived at the surface, so the code and the
  sentence cannot disagree, and a code this build has no sentence for still shows
  something true rather than nothing.

- **AC6** At 0.5× speed, audio plays with its pitch intact and the project is
  unchanged when the speed changes. The stretcher's own lanes MUST show that a
  tone keeps its frequency at 0.25×, 0.5×, 0.75×, 1.5× and 2×; that the output
  length follows the inverse of the speed; that the level does not move; that a
  silent channel stays silent; that a stream cut into blocks anywhere produces
  the same samples as one pass; and that 1× is a byte-for-byte copy, because the
  unmodified path is what every other lane measures. Both paths that can start
  the mixer MUST ask the same question and neither asks about speed any more. Both
  speed menus — docked and full screen — MUST carry the note, built from one
  shared item rather than written twice, and the note MUST describe what the
  mixer does now rather than a silence this build no longer produces. The tail
  MUST survive: measured through the preview's own 250 ms block size, three
  seconds at 0.5× delivered 283 648 of the 288 000 frames it owed until the
  producer flushed, so a lane MUST compare a flushed stream against the frames the
  speed implies AND assert the unflushed one is short. The reach's boundary MUST
  be pinned by a lane that asserts BOTH sides — that 100 Hz and above keep their
  pitch, and that the frequencies outside it measure what the module doc says they
  measure — because a doc claim with nothing asserting it is how a limit that was
  measured quietly becomes one that was guessed. And a lane MUST pin the
  relationship that made chunking necessary: one slowed block is bigger than the
  ring, and ring-sized pieces reassemble into exactly that block. That lane MUST
  drive the SHIPPED push against a real producer and ring with a real consumer
  draining it, and it MUST push on its own thread with a deadline: the regression
  it exists for does not fail, it blocks, so a lane that called the push inline
  would hang the suite instead of reporting the defect.
- **AC7** A stale frame from a previous generation is rejected, not presented.
- **AC8** Sequence rate, canvas and zoom: rate and canvas are undoable, zoom is
  not.
- **AC9** The pacing requirement P1 holds on the reference workload at a release
  build on each measured host, and at least one run MUST exercise a speed other
  than 1×: `preview_playback_benchmark` takes `OR_PREVIEW_BENCH_SPEED` and must
  re-read its origin AFTER the speed change, so a run at 0.5× or 2× reports drift
  against the rate the playhead is actually following rather than against wall
  time.
- **AC10** A banded scope measurement equals the serial one on every band
  boundary, the lookup tables it uses equal the formulas they replaced over their
  whole domain, and a preview publish after the change names its own stage in a
  trace.

- **AC11** A banded measurement MUST be sized for the machine by measurement, not
  by a round number, and the lane that pins the size MUST name the shipped
  constant rather than repeat its literal: a cap of eight left more than half a
  20-core host's cores idle for the scope walk (a median 2.28/2.19 ms at 1280x720
  against 1.77/1.90 at sixteen), and the blur passes it shares a host with had
  already been corrected for the same reason.

- **AC12** A forward jump long enough to be a scrub (`five seconds` on a 24 fps
  stream) MUST seek rather than decode the frames in between, and MUST NOT seek
  when its own recorded evidence says walking is cheaper — the two readings of
  the same lane, `a_forward_jump_seeks_before_walking_every_frame` and
  `a_seek_that_still_walked_teaches_the_next_jump_to_walk`. Sequential playback
  MUST keep `seeks == 0` over thirty one-frame steps
  (`a_one_frame_step_never_seeks`).
- **AC13** The lanes that pin a seek decision MUST compare against the decision
  the code makes from the SEEK's own outcome, not against a second hand-written
  rule: `seek_walk_frames` is recorded inside the session, so a lane that
  pre-computed the break-even itself could pass while the shipped code never
  recorded anything.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1, AC2 | `apps/or_app/test/widget_test.dart`; `crates/or_cli/tests/commands.rs` (`timeline.sequence.set_frame_rate`) | widget + integration |
| AC3 | `scripts/ui_scenarios/playback-pacing.json` | journey |
| AC4 | `crates/or_media/tests/software_decode.rs::software_video_seek_produces_an_owned_exact_time_rgba_frame` | integration |
| AC5 | `crates/or_core/src/application/tests/queries.rs`; preview revision guards in `crates/or_app_bridge/src/preview.rs` | unit + integration |
| AC6 | `crates/or_audio/src/stretch.rs::a_stretched_tone_keeps_its_pitch`, `::a_flushed_stream_delivers_the_frames_an_unflushed_one_drops`, `::a_faster_speed_shortens_the_audio`, `::a_slower_speed_lengthens_the_audio`, `::a_stretched_signal_keeps_its_level`, `::a_silent_channel_stays_silent`, `::a_stream_cut_anywhere_is_the_same_stream`, `::a_unity_speed_copies_its_input`, `::padding_the_stream_with_silence_delivers_every_frame`, `::the_aligner_keeps_its_pitch_down_to_a_hundred_hertz_and_not_below`, `::a_speed_that_is_not_a_positive_number_is_refused`; `crates/or_audio/src/lib.rs::a_slowed_block_is_larger_than_the_ring_that_must_hold_it`, `::a_stretched_clock_converts_at_the_speed_it_was_given`, `::a_slowed_clock_converts_at_the_speed_it_was_given`, `::the_two_conversions_are_inverses_at_every_supported_speed`; `crates/or_app_bridge/src/preview.rs::a_prepared_tick_at_a_non_unit_speed_starts_the_mixer_the_same_way`, `::a_speed_change_leaves_the_transport_playing`; `apps/or_app/test/widget_test.dart::both speed menus offer the stretching note`, `::skip and speed controls reach the preview gateway` | widget + unit |
| R7 | `crates/or_app_bridge/src/preview.rs::audio_failure_tests::{an_unreadable_clip_is_a_source_failure_with_a_sentence_of_its_own, a_build_fault_and_a_device_stop_are_not_one_sentence, a_worker_failure_reaches_the_snapshot_with_its_own_code}`, `apps/or_app/test/project_error_message_test.dart::{a preview failure reads as a sentence, and a superseded one says nothing, an audio failure names the device or the clip, never the mixer}`. **Proven red**: the snapshot folding the detail instead of the sentence reports `the engine's detail must not be the sentence: decode failed`; the device sentence without its next step fails the separation lane; a source failure carrying `AUDIO_PLAYBACK_FAILED` fails both the sentence lane and the snapshot lane; and the app's table returning the message fails `AUDIO_SOURCE_UNREADABLE must not repeat the mixer's own words` | unit + widget |
| AC7 | `crates/or_media/tests/software_decode.rs::cancelled_software_video_seek_returns_before_opening_media` | integration |
| AC8 | `crates/or_app_bridge/src/preview.rs::a_canvas_exports_at_its_exact_size`; `apps/or_app/test/widget_test.dart` | unit + widget |
| AC9 | `python3 scripts/or_ui.py run scripts/ui_scenarios/playback-pacing.json` (release build, `OR_PACING_LOG`) | journey |
| R10 (texture lifetime) | `scripts/ui_scenarios/fresh-user-first-video.json` steps 18–19 (`wait_key ^or-viewer-texture-[0-9]+$`, `expect_absent Viewer texture unavailable`); proven red on Debian with `packages/or_viewer_texture/linux/or_viewer_texture_plugin.cc` reverted | journey |
| P1–P3 | `scripts/ui_scenarios/performance-profiles.json` on each host | journey |
| AC11 | `crates/or_render/src/scopes.rs::a_large_frame_is_banded_to_the_shipped_cap` (asserts the shipped `MAX_SCOPE_WORKERS` AND that the band count follows it — red if either moves alone) | unit |
| P6, AC12 | `crates/or_media/tests/software_decode.rs::a_forward_jump_seeks_before_walking_every_frame` (a five-second jump on the 24 fps fixture must take exactly one seek — **proven red** by removing the jump rule, by scoping it to backwards jumps only, and by never seeking on a rated stream); `::a_seek_that_still_walked_teaches_the_next_jump_to_walk` (the second identical jump must NOT seek — **proven red** by fixing `seek_walk_frames` at zero, and by letting the decoded-frame fallback overrule the rate's verdict); `::a_one_frame_step_never_seeks` | integration |
| AC13 | the same lanes: `seek_walk_frames` is written by the session, so no lane re-derives the break-even | integration |
| P5, AC10 | `crates/or_render/src/scopes.rs::tests` (`a_banded_measurement_is_the_serial_measurement` compares a banded measurement against a serial reference at 640x480, 853x480, 1280x720 and 1920x1080 — **proven red** by letting the bands overlap by a row and by dropping the reduced-grid waveform column mapping; `every_band_boundary_lands_inside_the_frame` pins the partition at heights 480/721/1080/1081 — **proven red** by the same overlap; `the_lookup_tables_are_the_formulas_they_replaced` walks every luma level and every chroma code — **proven red twice**, once per table, by dividing by 255 instead of 256; and `a_small_frame_is_not_split_and_still_measures_the_same` pins the threshold where the split would cost more than it buys) | unit |

## Non-goals and rejected alternatives

- No looping playback and no variable-speed audio: resampling audio at arbitrary
  rates is not implemented, and the UI states the limitation instead of shipping
  pitched audio.
- No hardware decode path is approved; 1080p software decode is the current path
  and measures well under one core on the reference host, so decode is not the
  preview bottleneck on macOS.
- A hardware zero-copy texture path on Windows (D3D11/DXGI shared handle into
  Flutter) is **DEFERRED**: the measured bottleneck is decode after a seek, not
  the publish plus readback cost, so the copy path would optimise the wrong stage.
- Rejected on evidence: exact-target fast path in `frame_at` (inside the
  measurement spread), a decoder packet prefetch queue (gain did not survive
  contention), and slice-threaded decode (slower on both measured hosts).

## Open decisions

- Whether the transport should hold a hard real-time deadline (drop frames to keep
  the clock) or degrade by stretching is undecided for a heavily loaded host; the
  current behaviour is bounded work with a latest-frame mailbox.
- The frame-interval tolerance in P1 needs a stated percentile and a per-host
  baseline before it can be enforced as a gate rather than reported.

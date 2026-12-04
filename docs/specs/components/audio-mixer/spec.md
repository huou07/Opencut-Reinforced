# Specification — Audio mixer and clock

Status: READY
Last reviewed: 2026-11-13

Scope: mixing a block of timeline audio and delivering it on the device clock —
block cost, chunk lookup, resampling, underrun behaviour and the overrun budget.
Device-independent output buffering lives in `crates/or_audio`; the chunk cache and
the mixer itself live in `crates/or_app_bridge/src/preview.rs`.

Owning documents: [architecture/realtime-plane.md](../../../architecture/realtime-plane.md),
[features/effects-audio.md](../../../features/effects-audio.md).
Implementation: `crates/or_app_bridge/src/preview.rs`
(`mix_audio_window_cached`, `mix_audio_window`), `crates/or_audio/`.

## Purpose

Audio runs on a device callback with a hard deadline. A mixer that scans the whole
timeline per block spends the same fixed cost on a 93-clip project as on a small
one, and the cost lands on the one thread that cannot be late. This contract fixes
the block deadline, the lookup complexity and the evidence required to claim it.

## Requirements

- **R1** A 10 ms mix block MUST be produced within the audio deadline on every
  release host; measured basis is a mean well under 0.05 ms and zero overruns in a
  sustained run (see Performance).
- **R2** The mixer MUST locate the chunks that can overlap the block without
  scanning clips or chunks that cannot. Lookup cost MUST follow the number of
  chunks that actually overlap the block, not the size of the cache, and a block
  with no overlap MUST cost no scan. The measured mechanism (an `end` on each
  `CachedAudioChunk` plus `partition_point` to find the first chunk that can still
  overlap, stopping at the first chunk starting after the block) satisfies this;
  it is one acceptable implementation, not the contract.
- **R3** Mixing MUST be sample-exact and independent of block boundaries: the
  cached path and a full chunk scan MUST produce the same output for the same
  window, including a window starting in the middle of a clip.
- **R3a** Two clocks MUST never be compared directly. Decoded chunks are indexed
  by SOURCE time inside the media file; a mix block arrives in TIMELINE time. A
  chunk lookup MUST first map the block window into the clip's own source clock
  (`source_start + playback_rate × (timeline − clip.timeline_start)`), which is
  the inverse of the mapping the sample loop applies. The two clocks coincide
  only for a clip at position zero, so a lookup that skips this mapping passes
  every single-clip-at-zero test and silences every clip placed later — the
  defect a 317 s narration exposed, where a preview played 124 cues and the
  export played one.
- **R3b** A decode that starts mid-stream MUST be primed with codec history
  before its first sample is emitted. A codec frame's output depends on the
  frame before it — AAC overlap-adds adjacent MDCT windows, an MP3 frame borrows
  the previous frame's bit reservoir, and the resampler keeps filter history —
  and a track commonly declares no priming at all: the AAC track of an MP4
  reports `initial_padding` 0. A decode window that trusts the container's
  declared priming therefore begins on the wrong waveform, which is audible as a
  click wherever a window starts and makes a windowed decode disagree with a
  continuous one by up to a tenth of full scale. The decoder MUST prime with at
  least one codec frame of lead-in (two, as the shipped choice) and MUST discard
  the lead-in before emitting. This is the defect that made an export click every
  250 ms and made the cached and streaming mixers disagree on exactly the frame
  boundaries a window begins on.
- **R3c** A decode window MUST keep the samples that straddle the range it was
  asked for: the trim floors into the range at the start and ceils out of it at
  the end. Those samples are partly inside the range, they are what covers the
  range's first and last output frame, and the mixer cannot fill a frame it was
  never handed a sample for. Trimming them away (rounding the start up, the end
  down) left a silent frame at every boundary the range did not land on exactly
  — a one-frame hole at each block boundary on the streaming path, and a click
  at each clip start on the cached path.
- **R4** A clip's playback rate MUST be applied with a resampler, and a
  non-1× playback speed that the engine cannot resample MUST be silent rather than
  pitched or desynchronised (see
  [features/preview-playback](../../features/preview-playback/spec.md) R6).
- **R5** Chunk bounds MUST use the sample clock; an exact rational difference that
  overflows integer arithmetic MUST NOT corrupt a chunk boundary.
- **R6** The device callback MUST NOT allocate, lock or block. Preallocated
  storage only.
- **R7** An underrun MUST emit silence and MUST still advance device time; it MUST
  NOT stall playback or throw the clock off.
- **R8** Cached PCM MUST be bounded; the cache MUST account for its bytes and MUST
  evict or stream rather than grow without limit.
- **R8a** A track with more clips than one page MUST be addressed in full. A
  command that names a clip by id MUST page the track until it finds that clip
  rather than reading the first page and reporting the clip missing; `100` clips
  per page is a transport limit, never a ceiling on what a caller may edit.
- **R8b** A track is a mixer channel. Its fader and its pan MUST be stored on the
  track — not copied onto each clip — and applied to everything the track
  carries, after each clip's own gain and fades. Moving or trimming a clip inside
  a track MUST NOT change the level it plays at, and one fader change MUST NOT
  require editing every clip. Pan is a BALANCE, not a rotation: at centre both
  channels keep full level, and a full pan silences the far channel rather than
  moving the whole signal into the near one, which is the only law that leaves a
  centred stereo mix untouched. The fader shares the clip gain range and the pan
  is bounded, and a state outside either MUST be refused rather than clamped:
  playing something other than what was asked is how a mix stops matching what
  the screen says. Both fields are optional on the wire, so a project written
  before a track had a fader opens at unity and reserialises unchanged.
- **R8c** A clip's audio MUST pass through its processing chain in one order:
  noise reduction, then EQ, then compression. The order is the contract, not an
  implementation detail — compressing before gating raises the noise floor the
  gate exists to remove, and EQ-ing after the compressor re-shapes a signal whose
  level the compressor set. Each stage is opt-in and absent by default, so a
  project written before a stage existed sounds exactly as it did.
- **R8d** Each processing stage MUST do what its name and its units promise:
  - a **flat EQ is the identity**, byte for byte, not merely close: an "off"
    control that changes the samples is a control that lies;
  - an EQ band gain is the change at its own frequency, measured in the units the
    parameter states, and a boost and a cut of the same size are symmetric;
  - a **compressor** reduces material above its threshold by the amount the ratio
    states and leaves material below it untouched; makeup gain is exactly the
    reduction it compensates; and both channels share one detector, so a stereo
    image cannot shift when one side is louder;
  - every stage keeps its state across render blocks, so the output is invariant
    to block size: a preview at one buffer size and an export at another MUST
    produce the same samples.
- **R8k** A clip's gain and pan MUST be automatable over its own time, and the
  automation MUST be a change **over** the fixed fader rather than a replacement
  for it: a curve that sits at 0 dB adds nothing, so lowering a clip still lowers
  the whole phrase it belongs to. Automation time is an offset from the clip
  start, so a trimmed clip's curve travels with the picture it was drawn for, and
  it MUST be evaluated per sample rather than per mix block — a 10 ms block is 480
  frames, and a level that steps once per block clicks on a fast move. The
  consequence is a requirement on the implementation: the block's own offset
  inside the clip MUST be added to the frame index. The first version omitted it
  and restarted the curve at every block; a block-size lane caught it.
- **R8f** A track's level MUST be measured on that track's own contribution, not
  on the mix, and the meter MUST hold rather than report the current block. A
  person balancing a voice against a bed asks "which of these two is loud", and a
  meter reading the sum answers neither. The hold exists because the block that
  clipped is over before the eye arrives: a meter that only showed the current
  block would flick through a clip nobody saw. Peak and RMS are reported
  separately, because a track can be loud with quiet peaks or quiet with one sharp
  transient. Clipping is a **count**, not a flag: one clipped sample in a minute
  and a block of nothing but clipping are different reports. Silence MUST be
  distinguishable from full scale in every default: a dB value of `0.0` is full
  scale, so a defaulted reading MUST mean silence (-120 dBFS) and a derived
  `Default` on a decibel type is a defect. The measurements MUST live beside the
  frame rather than being recomputed from a published buffer, and a new program
  MUST clear every hold, because a hold from the previous edit would describe
  audio this timeline no longer has. A hold MUST be **clearable by the person
  reading it**: they see a track clipping, lower its fader, and then need the
  number to stop describing the moment they already fixed. A reset MUST forget
  every hold while keeping the track list, and the control MUST be absent rather
  than present and inert when there is no session to reset against. A test of a
  reset MUST require a **live reading first** and MUST NOT accept silence as its
  evidence: a clip allowed to play to its end also reads silence, so a reset
  asserted against `Silent` alone passes without ever being used.
- **R8j** Muting and soloing MUST be decided **per output**, not per track kind.
  A track contributes a picture, or sound, or both: a video track's own soundtrack
  reaches the same mix as an audio track's, so an audio solo MUST silence it — a
  solo that counts only audio-kind tracks leaves the isolation partial, with
  nothing on screen saying so. A visual solo MUST NOT hide or silence anything an
  audio track contributes, because an audio track has no picture to hide; making it
  answer a question it cannot answer silently drops it from the mix. Two decisions
  (`render_track` for the picture, `render_audio` for the mix) rather than one flag,
  because one flag cannot express "picture off, sound on".
- **R8h** Every audio track MUST be listed in the meter, whether or not it is
  currently audible. A muted (or un-soloed) track contributes no clip, so a meter
  list built from the clips makes that track's row disappear: a person who mutes a
  track would watch it vanish and could not tell "muted" from "deleted", nor see
  which track the remaining silence belonged to. The list is built from the
  timeline's tracks, in timeline order, and a muted row reads silence rather than
  being absent. A track with **no meter entry at all** MUST still be listed: meters
  are created lazily by the mixer, so a muted, un-soloed, or not-yet-played track
  has none, and a row list built by filtering on meter presence describes which
  tracks happened to contribute samples rather than which tracks exist.
- **R8g** The summed output MUST be metered separately from its tracks, and the
  reading MUST be taken **before** the clamp. Every track can read under full scale
  while the sum is over it — two tracks at -6 dBFS are each fine and together they
  reach 0 — so without a master reading the first evidence of an overdriven mix is
  a distorted export, which is what shipped before this requirement. A level taken
  after clamping would read exactly 0 dBFS and could not distinguish a signal that
  touched the ceiling from one that went through it.
- **R8o** The mixer MUST report the programme's **integrated loudness**, gated the
  way a delivery spec gates it, separately from any peak reading.
  - Loudness is a K-weighted power average over 400 ms blocks, integrated over the
    whole programme — not a peak, and not a per-block number wearing the same name.
  - Two gates are required and neither substitutes for the other: an **absolute**
    gate at −70 LUFS so silence is not averaged in, and a **relative** gate at 10 LU
    below the ungated mean so a loud scene is not averaged away by quiet ones.
  - A partial block at the end is **discarded**, not scaled up.
  - The reading MUST be taken on the samples the device is about to play, before
    the output clamp.
  - A peak measured on the decoded samples MUST be called a **sample peak**. An
    inter-sample ("true") peak requires oversampling; reporting one without it
    understates the level, which is exactly where a delivery limit lives.
  - **R8p** The mixer MUST also report the **inter-sample (true) peak in dBTP**,
    measured by oversampling 4× with BS.1770-4 Annex 2's interpolation filter,
    and MUST omit the reading rather than floor it when nothing has been heard.
    Measured against `ffmpeg ebur128` on the repository fixture the two agree to
    **0.01 dB** (−17.60 dBTP both), and the earlier "3.0 dB gap" recorded here
    was not an inter-sample peak at all: it was FFmpeg's mono→stereo upmix
    attenuating by 3.01 dB, a path OR's own decoder also takes. A true-peak meter
    whose number moves by 3 dB because the operator changed a channel count is a
    number nobody can act on, so the two are reported apart — the sample peak for
    what the converter writes, the true peak for what a spec rejects.
  - A true-peak meter MUST prime its filter history with the first sample it
    sees. A filter started on zeros invents a transient: a 1 kHz tone at 0.5
    amplitude, whose crest is exactly 0.5, read **0.56** (−5.03 dBTP against a
    sample peak of −6.02) until the window was primed, which is 3 dB of
    inter-sample peak that does not exist.
- **R8w** The mixer MUST be able to turn a loudness measurement into the ONE
  control that acts on it, because a readout that says "−4.2 LU from broadcast"
  and leaves the correction to the reader is a meter with no knob.
  - The answer MUST be the **absolute** master gain that lands on the target, not
    a delta: a surface that sent a delta would have to read the current gain
    first, and a read between an edit and its write is how two surfaces come to
    disagree about what the mix is.
  - Each delivery target's published number MUST live in exactly one place, so the
    readout and the correction cannot disagree about what "broadcast" means.
  - The answer MUST say when the master's own range stopped it short, and MUST
    say that a mix which cannot reach its target needs its LEVELS changed rather
    than a bigger fader.
  - With a limiter ceiling set, the answer MUST NOT promise that one application
    finishes the job: the master is measured after the gain and the limiter, so
    the move is partly absorbed and the surface MUST re-measure.
  - Below a deadband the answer MUST be described as already on target, and no
    Apply MUST be offered — a button that writes the gain a mix already has
    reports work nobody did.
  - A programme with nothing above the loudness gate MUST have NO correction:
    answering 0 dB would claim a silent programme is finished.
  - The sentence a person reads MUST be written in the domain, not in a widget,
    so the panel, the CLI and an agent's report cannot describe the same
    arithmetic three ways.

- **R8q** Voice enhancement MUST be one setting with three stages, applied in the
  order hum → de-ess → de-reverb, and each stage MUST measure what its name
  claims. Hum removal is four narrow notches at a stated mains frequency (50 or
  60 Hz) and its first three harmonics, because a ground loop is a comb rather
  than a tone and the fundamental alone is inaudible on most playback systems.
  The de-esser's detector is a high band (above 4 kHz) but it attenuates the
  **whole** sample, because turning down only the band leaves the voice's own high
  harmonics pumping with the "s". De-reverb compares the current level to the
  level one syllable ago — a reference that falls six decibels in 60 ms — rather
  than to a long-decayed peak, so a quiet word after a loud one is not mistaken
  for room. All three are amount-based except the hum's frequency, which only the
  recordist knows. Every stage disengaged MUST be the identity.
- **R8s** The inspector MUST offer the three voice stages as one switchable
  section (`VOICE ENHANCE`), with the hum as a 0/50/60 Hz choice rather than a
  number field, and each amount as a 0–100 slider. Switching the section on MUST
  engage a setting that is safe on a voice — 50 Hz hum removal, 40% de-essing and
  no de-reverb — because the first tap is a person asking to hear an improvement,
  not to audit three controls. Switching it off MUST store no enhancement at all.
- **R8r** A stage whose parameters are absent from the file MUST be off, and
  engaging none of the three MUST store nothing. The key-set lane that guards the
  durable mirror MUST populate every optional field, because a comparison of
  default values compares two objects that both omit everything optional and
  cannot see a renamed field.
- **R8t** A room MUST be a send with four controls a person can reason about —
  decay time, mix, size and damping — and MUST leave the dry signal at its level.
  The decay time is how long the tail takes to fall 60 dB, and the delays are
  mutually prime so the tail does not ring on one pitch; size scales the delays,
  because a room that gets bigger without sounding further away is only a longer
  reverb. Damping sits **inside** the feedback loop so each reflection is duller
  than the one before. A mix of zero MUST store no room, and the section MUST be
  off until a person turns it on: a panel that opened with a hall engaged would
  change how a project sounds before anyone asked.
- **R8u** The Levels workspace MUST show where the summed output's energy sits,
  as log-spaced bands from 40 Hz to 16 kHz. A band MUST report its loudest bin rather
  than its total energy — a total makes every low band dwarf every high one — and the
  transform MUST be windowed, because an unwindowed one leaks a tone across the whole
  display. Every band MUST scale against the same floor the meters use, so two
  readings are comparable by eye instead of each being normalised to its own maximum.
  A spectrum MUST NOT be drawn before a full window has been heard: a half-filled
  window is a spectrum of a step. Band edges MUST travel with the levels, because the
  analyser owns the layout and a display that assumed its own would label an axis
  nobody measured.
- **R8v** A chorus MUST be a short delay swept continuously, mixed back with the
  dry signal, and MUST NOT quiet the dry voice to make room for itself. The sweep is
  what a person hears as width: a fixed delay is a doubled voice, and a copy that never
  moves reads as one voice at double level. Reads MUST be interpolated, because a
  nearest-sample read quantises the sweep into steps that are audible as roughness on
  a sustained note. Voices MUST start a third of a cycle apart so two copies are not
  one copy at double level, and the stage MUST run after the echo and before the room:
  doubling a repeat is not what a chorus is for, and a room that diffuses the doubled
  signal is what a send in a real mix does. A mix of zero MUST store no stage, and a
  rate or depth past the engine's limit MUST be refused rather than clamped.
- **R8n** A delayed stage MUST keep its line across blocks, and a seek MUST
  replay enough of the clip to refill it. Every filter before it reads its
  neighbours; a delay reads samples from up to two seconds ago, so its state is
  two orders of magnitude larger than a block and it is the stage where a seek is
  most visibly wrong — a cold line plays silence where a listener expects the tail
  of a word they just heard. The warm-up window is therefore the longest delay the
  model accepts, not the gate's decay.
  The delay is a **send and return**, not a crossfade: the dry signal keeps its
  level and the repeats are added, because an echo on a voice has to leave the
  words intelligible. The damping filter sits **inside** the feedback loop, so each
  repeat is duller than the one before; filtering the input instead would make
  every repeat equally bright, which is a copy rather than a room.
  `scripts/ui_scenarios/echo-clip.json` drives the inspector section and asserts the
  saved project, so the stage is reachable without the CLI.
  The line is allocated once, at the model's maximum, so moving the delay control
  never allocates in the audio callback. A delay shorter than a millisecond is a
  comb filter and a feedback of 100 % never decays; both are refused rather than
  clamped. An echo that mixes nothing is stored as absent.
- **R8m** A mix that can be over MUST have one control that can catch it, and
  that control MUST be the last thing in the graph. The master is one gain and one
  optional limiter ceiling, in that order: the gain lifts or lowers everything,
  then the ceiling holds the result. Reversing them would let the gain put the mix
  back over a ceiling the limiter had just removed.
  The limiter MUST attack **per sample**, not through an envelope. A compressor's
  envelope is smooth by design, and a smooth gain that is still above the ceiling
  for a few samples lets through exactly the overloads the limiter exists for; the
  first sample of a peak must already be under the ceiling. The release is
  gradual, so the recovery is not a click, and both channels take the same gain so
  the stereo image cannot shift. A ceiling of 0 dBFS is still a limiter, because
  the output converter's clamp truncates a waveform rather than holding it.
  The preview and the export MUST run the same stage through the same helper: a
  master that only existed in the preview would be a fader that changes what you
  hear but not what you ship. A master this build cannot represent MUST be refused
  with a message that says which bound was crossed, never clamped.
- **R8e** A seek into a clip MUST prime every stage that carries state, not only
  the gate. An EQ or a compressor starting cold mid-clip clicks exactly where the
  gate would have.
- **R9** The mixer MUST NOT mutate project state.
- **R10** Gain, pan, mute and ducking MUST be applied in the audio engine, not in
  the UI layer.
- **R11** A stateful per-clip DSP stage MUST outlive the block it processes. The
  export scopes the noise-gate map to the export, not to a mixer call: a map
  rebuilt per block re-opens the tail the gate exists to hold down.
- **R12** A seek MUST NOT change how a stateful stage treats the audio it lands
  on. Playback that starts inside a gated clip primes that clip's gate from the
  clip's own earlier audio — at most `GATE_PRIME_SECONDS` (20 s) of it, the span
  the peak reference can still remember — so the preview plays the same take the
  export wrote. Priming is an improvement, never a refusal: a clip whose history
  cannot be decoded plays with a fresh gate, as it did before.

## Data model and invariants

- `CachedAudioChunk { timestamp, end, samples }` — `end` is the timestamp one past
  the chunk's last sample, in the clip's timeline.
- `CachedAudioClip` holds ordered chunks and reports its byte size.
- Chunks are ordered by `timestamp`; `end` is monotonic with `timestamp` for a
  clip at a fixed rate, which is what makes `partition_point` valid.
- A block is `[block_start, block_end)` in exact rational time; membership is
  half-open.
- One `NoiseGate` belongs to one clip id and lives for as long as the render does:
  `produce_audio` hoists the map outside its playback loop and `export_program`
  hoists it outside the writer loop, so both paths carry the same invariant.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `mix_audio_window_cached` | bounded chunk lookup, mixing, resampling per clip |
| `mix_audio_window` | reference path over decoded chunks |
| `or_audio::AudioBuffer` | device-independent bounded output buffer, clock, pacing decision |
| shell / bridge | deciding which clips are audible and preparing the cached chunks |

## Errors, cancellation and recovery

- A missing audio output device MUST be reported as a device error per tick, not as
  a mixer failure.
- A resampler that cannot be constructed for a rate is a typed error for that clip,
  not a silently silent clip.
- An eviction MUST NOT corrupt an in-flight block; the block either has its chunks
  or reports the miss.

## Performance and resources

- Block cost requirement: mean under 0.05 ms per 10 ms block and **zero overruns**
  in a sustained run (≥30 000 blocks) on each measured host.
- Measured basis before and after the chunk index (same workload, 10 ms blocks):

  | Host | mean before | mean after | max before | max after | overruns before | after |
  |---|---|---|---|---|---|---|
  | Windows | 5.633 ms | 0.021 ms | 18.701 ms | 0.329 ms | 7 | 0 |
  | macOS | 0.829 ms | 0.005–0.006 ms | 3.300 ms | 0.081 ms | 0 | 0 |
  | Debian | 1.000 ms | 0.007 ms | 5.590 ms | 0.079 ms | 0 | 0 |

- Under load (a preview benchmark plus three concurrent audio runs) Windows held
  mean 0.022–0.024 ms, max 7.407 ms, and **0 overruns in 91 413 blocks**; the
  remaining spikes are scheduler/DPC interference, not mixer work.
- The mixer MUST stay O(chunks overlapping the block), not O(chunks in the project).
  The original implementation scanned ~27 000 chunks across 93 clips per block.

## Cross-platform behaviour

- The requirement and its measurement are the same on all three hosts; the absolute
  numbers differ by an order of magnitude because of callback scheduling.
- Debian now has a working output device and was re-measured on it (2026-11-13):
  `alsa:default` opens as F32/2 ch/48 kHz through `plug` at `S32_LE`, the stream
  reaches `RUNNING`, and the device clock drifts −14.1 ppm over 120 s. Callback
  cost on the real device is mean 22.3–23.6 µs, p99 40 µs, max 111.1 µs against a
  21.33 ms period with zero overruns, which is the same order as the null-sink
  rows, so the mixer's own cost was never hidden by the sink. A loopback capture of
  OR's output reproduces a 440 Hz tone at −18.00 dBFS with 153.9 dB SNR and a
  bit-exact 1.000021 s silence, so samples reach a PCM sink unaltered. What is
  still **UNVERIFIED** is physical audibility: that host's only output route is a
  front headphone jack with nothing plugged in and no internal speaker, so no
  microphone in the room picks the tone up. Device, clock, callback and digital
  signal are verified; a person hearing it is not.
- Android has no audio output in the current preview path and is not a release
  target.

## Acceptance criteria

- **AC1** The cached mixer and a full chunk scan produce identical output for the
  same window.
- **AC2** The same holds for a window that starts in the middle of a clip.
- **AC3** A clip playback rate other than 1× is resampled, not pitch-shifted.
- **AC4** Chunk bounds stay correct when an exact rational difference overflows.
- **AC5** The device callback performs no allocation.
- **AC6** A sustained run reports zero overruns and a mean under 0.05 ms per block
  on a measured host.
- **AC7** An underrun emits silence and device time still advances.
- **AC8** A project with ~27 000 cached chunks shows no fixed per-block cost growth
  compared with a small project.
- **AC9** A gated clip's tail holds across a block boundary on the streaming path:
  the same assertion as the export's AC11 in
  [features/effects-audio](../../features/effects-audio/spec.md).
- **AC10** A seek into a gated clip plays the tail the export wrote: the primed
  preview's energy at the landing instant differs from an unprimed one by the
  gate's whole attenuation, and priming never refuses to play.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_app_bridge/src/preview.rs::cached_export_mixer_matches_the_direct_mixer` | unit |
| AC2 | `crates/or_app_bridge/src/preview.rs::cached_mixer_matches_a_full_chunk_scan_from_the_middle_of_a_clip` | unit |
| AC3 | `crates/or_app_bridge/src/preview.rs::audio_mixer_resamples_at_the_clip_playback_rate` | unit |
| AC4 | `crates/or_app_bridge/src/preview.rs::audio_chunk_bounds_use_sample_clock_when_exact_rational_difference_overflows` | unit |
| R3a | `crates/or_app_bridge/src/preview.rs::a_clip_placed_later_on_the_timeline_is_audible_in_the_cached_mixer` (a clip at 60 s must fill the block covering it and stay silent before it), `::the_cached_and_streaming_mixers_agree_on_a_multi_clip_timeline` (six clips walked through both mixers for a minute) | unit |
| R3b | `crates/or_media/tests/software_decode.rs::an_audio_window_decoded_alone_matches_a_continuous_decode` (a 1600-frame window decoded alone, from a fresh decoder at each of 15 block boundaries, must match one continuous 4 s decode to within one 16-bit LSB; it drifted 1.16e-1 before the lead-in) | integration |
| R3c | `crates/or_media/src/decoder.rs::audio_clipping_keeps_the_sample_that_straddles_the_range_start` (a range starting a third of a sample in keeps that sample), `crates/or_app_bridge/src/preview.rs::a_streamed_block_fills_its_first_frame_from_a_real_clip` (five block boundaries of a real AAC clip each mix a non-silent first frame) | unit, integration |
| R8k | `crates/or_audio/src/lib.rs::automation_tests::a_gain_curve_moves_the_level_where_it_says` (a 0 → −6000 mdB → 0 curve over one second: unity at the start, half at the middle, unity at the end), `::a_gain_curve_multiplies_the_fader_instead_of_overriding_it` (a curve sitting at 0 dB is byte-identical to no curve at the same fader), `::a_pan_curve_moves_the_image_and_keeps_the_mono_sum` (a −10000 → +10000 pan silences the right at the start and nearly the left at the end), and `::a_curve_gives_the_same_samples_whatever_the_block_size` (**proven red** by dropping the block offset: `0.47202513 vs 0.5`) | unit |
| R8a | `crates/or_cli/tests/semantic_cli.rs::headless_set_text_reaches_a_caption_past_the_first_page` (cue 120 of a 130-cue track is restyled) | integration |
| R8j | `crates/or_app_bridge/src/preview.rs::an_audio_solo_silences_a_video_tracks_soundtrack` (a video clip with sound plus an audio track: before a solo one clip reaches the mix, after soloing the audio track none do and the picture is still one clip — proven red by restoring the audio-kind-only solo, `a soloed audio track must silence the video track's soundtrack; 1 clip(s) still reach the mix`) | unit |
| R8h | `crates/or_app_bridge/src/preview.rs::a_muted_track_keeps_its_meter_row` (built through the real `load_program_from_session`: the track is listed with its clip, then muted the way the header does it — the clip leaves `audio_clips` and the track stays in `audio_tracks`; proven red by adding `&& render_track` to the push, `left: []`) and `::a_track_with_no_meter_still_gets_a_row` (two tracks with no meters must produce two rows reading silence — proven red against the `filter_map` that dropped them, `a track with no meter must still be listed, or the row disappears`) | unit |
| R8q/R8r | `crates/or_audio/src/lib.rs::voice_enhance_tests` (a 60 Hz hum falls while 400 Hz passes within 1 dB and every harmonic is notched, so a filter that removes everything and a stage that does nothing both fail; a 7 kHz burst is pulled down while 200 Hz passes; a decay is turned down but a steady tone is not; a disengaged enhancer is the identity; the amount scales the work) and `crates/or_core/src/project_document.rs::tests` (`the_durable_settings_mirror_*`, both lanes now on an every-field-set fixture — **proven red** by renaming `voice_enhance` to `voice_enhance_v2`, which the previous default-value fixture could not see) |
| R8s | `apps/or_app/test/inspector_audio_validation_test.dart` (a panel round trip keeps all three values; an off stage passes as null; each engaged stage is named in the summary; `copyWith` leaves the stages it was not asked about alone) and `crates/or_app_bridge/src/api/project.rs::tests::a_voice_enhancement_reaches_the_dialog_as_engaged_or_absent` |
| R8t | `crates/or_audio/src/lib.rs::reverb_tests` (a room leaves a tail after the sound stops while leaving the dry level alone; a longer decay lasts longer; a centred sound stays centred; a loud burst does not run away; and the stage is reached through the clip chain, which is the lane that fails when the stage is deleted) and `apps/or_app/test/inspector_audio_validation_test.dart` (`reverb round trip`: the four values survive, an off room is null, the summary names the decay and mix, and `copyWith` leaves the fields it was not asked about alone) and `apps/or_app/test/widget_test.dart::the room section reaches the clip only when it is switched on` (**proven red** by dropping `reverb: _reverb,` — `an engaged room must reach the clip`) |
| R8u | `crates/or_audio/src/spectrum.rs::spectrum_tests` (a known pair transforms to a known result; a tone lands in the band that contains it and not at 14 kHz; two tones are two peaks with a silent gap; a loud tone does not haze the neighbouring band — **proven red** by deleting the window, which measured 43 dB and is why the threshold is 60; a tenfold amplitude reads 20 dB; silence reads the floor; a partial window says how full it is; the bands tile the range with no gaps) and `apps/or_app/test/spectrum_panel_test.dart` (the scale is comparable between readings, a non-finite level draws nothing, labels use the unit a person reads, and an unmeasured spectrum states that instead of drawing bars — **proven red** by replacing the scale with a constant) |

| R8v | `crates/or_audio/src/lib.rs::chorus_tests` (a silent chorus is the identity; a send adds level without turning the voice down; the delay sweeps rather than sitting still — **proven red** by pinning the sweep to zero; the voice count scales the work and past the maximum is refused; the bounds refuse what the engine cannot do; and the stage is reached through `ClipDsp`, **proven red** by deleting the call) and `crates/or_cli/tests/commands.rs::a_chorus_is_written_kept_and_cleared_through_the_verb` (**proven red** by testing the value flags with `Options::flag`, which stored nothing while `or --help` advertised them) and `apps/or_app/test/widget_test.dart::the double section reaches the clip only when it is switched on` (**proven red** by dropping `chorus: _chorus`) |
| R8p | `crates/or_audio/src/meter.rs::true_peak_tests` (a quarter-rate tone at 45° reports its crest between samples — proven red by returning the sample peak; a tone sampled at its crest gains nothing, which stops the lane passing with a constant +3 dB offset; silence stays silent; a peak split across two blocks is not lost) and `apps/or_app/test/meter_master_test.dart` (both peaks are stated, the spec's one first; an unmeasured true peak is omitted rather than floored) |
| R8o | `crates/or_audio/src/meter.rs::loudness_tests` (a 1 kHz sine at −20 dBFS reads near −20 LUFS; halving the amplitude moves loudness by ~6 LU; silence has no integrated value; **an 8 s quiet tail does not pull the programme down — proven red by deleting the relative gate: `an 8 s quiet tail moved the integrated loudness by 6.9879155 LU`**; a programme below the absolute gate is not measured; the sample peak is reported independently of the gate; a reset forgets the programme; the distance from a target is signed; the −0.691 offset) and `apps/or_app/test/meter_master_test.dart` (the readout states its value and both distances — proven red by returning `'—'` for every distance; a programme with nothing above the gate says so); `scripts/ui_scenarios/loudness-readout.json` | unit, widget, journey |
| R8w | `crates/or_core/src/loudness_target.rs` (nine lanes: raise/lower by the published gap; the answer is absolute not relative; the two targets differ by 9 LU; a master that cannot reach sets `clamped`; a ceiling sets `limiter_engaged`; nothing measured has no distance; a mix on target is described as such; a mix inside the 0.05 LU deadband is not actionable; every target round-trips its wire name), `crates/or_app_bridge/src/api/project_preview.rs` (three lanes through `target_core`), `crates/or_cli/tests/commands.rs::a_loudness_correction_names_the_move_and_says_when_a_fader_cannot_make_it` (**proven red** by computing from a gain of zero: `-6 dB` + 4 LU answered `+4200` instead of `-1800`), `apps/or_app/test/meter_master_test.dart::loudnessCorrectionTests` (the sentence on screen, each chip naming its own target, Apply handing the correction back; **proven red** by unmounting the row and by dropping the deadband check from a fixture that OFFERS an `onApply`) | unit, cli, widget |
| R8n | `crates/or_audio/src/lib.rs::echo_tests` (a repeat arrives at the delay and nowhere earlier — proven red by reading one frame behind the cursor: `the line answered before its delay: 0.92705095`; feedback repeats decay; damping softens later repeats; a reset forgets the line; a silent mix is the identity; the same at any block size; the chain puts the echo last and the buffer is exactly the longest delay); `crates/or_app_bridge/src/preview.rs::echo_seek_tests` (a clip with an echo is primed on a seek — proven red by dropping the echo from the predicate: `a delayed stage must be primed from the clip's own history` — and the priming window covers the longest delay) | unit |
| R8m | `crates/or_audio/src/lib.rs::limiter_tests` (six lanes: the first sample of a peak is already under the ceiling — proven red by deciding the gain from the previous sample, which left `a sample left the limiter at 0.9 above the ceiling 0.5011872`; a quiet passage is untouched; the reduction holds then recovers; a zero ceiling catches what the converter would truncate; the reduction is linked across channels; a reset opens it again); `crates/or_app_bridge/src/preview.rs::master_bus_tests` (the gain scales the sum, unity is the identity, a ceiling holds a sum that reaches full scale — proven red by deleting the limiter call: `a sample left at 1.6 above the ceiling 0.70794576` — and the gain runs before the ceiling); `apps/or_app/test/meter_master_test.dart` (the master states its gain and ceiling as values, a ceiling chip writes the ceiling it names and leaves the gain alone — proven red by ignoring the argument, and the controls are absent with no session) | unit, widget |
| R8g | `crates/or_app_bridge/src/preview.rs::a_master_reading_reports_a_sum_that_clips_when_every_track_is_fine` (two tracks at 0.5 amplitude must each read -6.02 dBFS with zero clipped samples while the master reaches full scale — proven red by measuring half the sum: `the sum of two -6 dBFS tracks must reach full scale, got -6.0206003`); `apps/or_app/test/meter_panel_test.dart` "the master sits apart from the tracks and can be over on its own" | unit, widget |
| R8f | `crates/or_audio/src/meter.rs` (`a_fresh_meter_holds_silence_and_not_full_scale` — proven red by restoring the derived `Default`, which makes every fresh meter claim 0 dBFS; `a_quieter_block_never_lowers_the_hold`; `the_hold_keeps_the_loudest_block_and_reset_forgets_it`; the amplitude, RMS, clipping and reset lanes); `crates/or_app_bridge/src/preview.rs::a_meter_reports_each_track_and_not_the_mix` (two tracks at 0.5 and 0.05 amplitude must read -6.02 and -26.02 dBFS while the block really is their 0.55 sum — proven red by measuring a zeroed buffer: `a 0.5 amplitude reads -6 dBFS, got -120`), `::a_meter_holds_the_clip_after_the_track_goes_quiet`; `apps/or_app/test/meter_panel_test.dart` (no audio says so, each track reports under its own name, silence is the word, a clipped track names its count, the bar is a decibel scale); `scripts/ui_scenarios/audio-levels.json` (the panel says no audio has played before playback, draws a row per track, and after `meter-reset` reads `Silent` again — the control reached the store), `apps/or_app/test/meter_panel_test.dart` "a reset control appears only when there is something to reset"; `crates/or_app_bridge/src/preview.rs::a_meter_reset_forgets_every_hold_and_keeps_the_tracks` (proven red by making `Meter::reset` forget only the peak: `a reset must forget the clip`) | unit, widget, journey |
| R8c–R8e | `crates/or_audio/src/lib.rs::dsp_tests` (flat EQ is the identity, a 12 dB mid boost lifts 1 kHz by 12 dB and leaves 100 Hz alone, a cut mirrors a boost, block size invariance for the EQ; a compressor reaching the level its ratio states, leaving sub-threshold material alone, makeup restoring the reduction, one detector across both channels) and `::clip_dsp_tests` (the chain order, no settings means no change, block size invariance for the whole chain); an export measured with `--eq-mid-db 12000` (-21.1 dB → -9.1 dB) and with a compressor plus makeup (-13.1 dB) | unit, export measurement |
| R8b | `crates/or_core/src/timeline.rs::tests::track_mix_is_optional_and_round_trips` (an old state reads unity, unity omits both fields), `crates/or_core/src/application/tests/queries.rs::a_track_fader_and_pan_travel_with_the_track_state` (the values reach the track; 999 000 mdB is refused), `crates/or_app_bridge/src/preview.rs::a_track_fader_and_pan_change_the_mix` (a right pan silences only the left; −6 020 mdB halves), `scripts/ui_scenarios/track-mixer.json` (the fader and pan reach the saved file) | unit, integration, ui journey |
| AC5, AC7 | `crates/or_audio/tests/realtime.rs::device_callback_does_not_allocate` | integration |
| AC6, AC8 | audio block rows recorded in [2026-11-10-preview-and-audio.md](../../../reference/performance/2026-11-10-preview-and-audio.md) (three hosts, load run) | measurement |
| AC9 | `crates/or_app_bridge/src/preview.rs::the_streaming_export_keeps_one_noise_gate_across_audio_blocks` | unit |
| AC10 (R12) | `crates/or_app_bridge/src/preview.rs::playback_that_starts_inside_a_gated_clip_hears_the_same_tail_as_the_export` (a seek one second into a burst-then-hiss clip: primed energy 0.023 against 1.534 unprimed, 38x / 16 dB quieter; the unprimed run is the defect, kept in the test) | unit |
| AC1 (both paths) | `OR_EXPORT_AUDIO=streaming` forces the block mixer so the cached and streaming export paths can be compared on one binary; the two decoded audio hashes matched on a gated project | measurement |

## Non-goals and rejected alternatives

- No mixer-side timeline scan, no per-block clip sort, no unbounded chunk cache.
- Reading the whole timeline per block was the original defect; it was replaced by
  the indexed lookup rather than by caching the scan result, because the scan cost
  is per block and the cache was already in place.
- Gain/pan/fades in Flutter widgets was rejected; DSP belongs to the audio engine.
- Variable-speed audio was rejected for this revision: the transport states the
  limitation instead of shipping resampled audio at arbitrary rates.

## Open decisions

- Physical audibility on Debian cannot be closed on that host: the device, its
  clock, its callback deadlines and a bit-exact loopback capture are verified, but
  the codec's only output path is a front headphone jack with nothing attached.
  Closing it needs a speaker or a plugged-in jack on that machine, not a code
  change.
- Whether the mixer should resample at arbitrary speeds (removing the silent-audio
  limitation) is undecided; it needs a resampler quality decision and a latency
  measurement.

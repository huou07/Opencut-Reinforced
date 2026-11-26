# A sound that keeps its pitch at every speed

Date: 2026-11-27 · Host: Debian, i5-13500T, Intel UHD 770 · Commits: see the
increment that added this page.

## The limitation this removes

`docs/features/preview-playback.md` declared, under "Known gaps":

> Audio is silent at any speed other than 1× until the mixer can resample at
> arbitrary rates. The menu states this rather than shipping pitched audio.

That was the honest description of a real rule: the mixer rendered 48 kHz
programme and the device clock counted device frames, so at any speed but 1× the
sound would have run at a rate the playhead was not following. Both places that
can start the mixer refused, and both speed menus said `Audio plays at 1× only`.

The gap could not be closed by resampling. A resampler changes duration and pitch
together, so a 0.5× voice becomes a different person — and the product's stated
position is that pitched audio is not shipped. The only processor that can serve
a transport is one that changes DURATION alone.

## What was measured first

A standalone prototype (`/tmp/wsola/proto.rs`, throwaway, not in the tree)
established the shape before any crate was touched. Two seconds of a 440 Hz tone,
processed in 250 ms blocks, measured by zero crossings:

```
speed=0.25  frames=3.9040 (want 4.0000) hz=440.0 peak=0.500 rms=0.354 rtf=0.045
speed=0.5   frames=1.9573 (want 2.0000) hz=440.0 peak=0.500 rms=0.354 rtf=0.035
speed=0.75  frames=1.3067 (want 1.3333) hz=440.0 peak=0.500 rms=0.354 rtf=0.024
speed=1.5   frames=0.6560 (want 0.6667) hz=442.0 peak=0.500 rms=0.354 rtf=0.014
speed=2     frames=0.4907 (want 0.5000) hz=440.0 peak=0.500 rms=0.354 rtf=0.011
block-independence: once=93184 chunked=93184 common=93184 maxdiff=0
```

Three things are worth reading off that block. Pitch is unmoved at every speed,
including the 0.25× where a resampler would put the tone two octaves down. The
level is unmoved too (`peak=0.500` is the input's own amplitude). And the
real-time factor is 0.011–0.045, so a preview that is already compositing a
picture spends at most a twentieth of its audio deadline on this.

The block-independence line is the one that decided the design. A stretcher
carries grain state, so a caller's block size must not be audible; `maxdiff=0`
over 93 184 samples means the block size is not merely close, it is not there.

## What shipped

`crates/or_audio/src/stretch.rs` — `TimeStretcher`, a WSOLA stretcher:

| number | value | the trade it settles |
|---|---|---|
| `GRAIN_FRAMES` | 2 048 (42.7 ms) | long enough to hold several periods of a low voice, short enough to follow a consonant |
| `SYNTHESIS_HOP` | 512 (a quarter grain) | four Hann windows at that spacing sum to a constant, so the level cannot pulse at the grain rate — the artefact the pitch shifter in the same crate documents at a two-tap overlap |
| `SEARCH_FRAMES` | 256 (5.3 ms) | spans the pitch period of everything above ~190 Hz; a wider search reaches lower voices at a cost in phase wander |

The ratio multiplies the ANALYSIS hop only, so the harmonic spacing is preserved
and only the duration changes. At exactly 1× the processor copies its input byte
for byte, because the unmodified path is what every other lane in the tree
measures.

`crates/or_audio/src/lib.rs` — `AudioClockMessage` gained a `speed: RationalRate`
and an `at_speed` builder. It counts DEVICE frames, and at a speed other than 1×
a second of device time carries `speed` seconds of timeline. `timeline_time` and
`device_frame_at_or_before` are now exact inverses at every speed, with the
inverse done by reducing the rate before multiplying so a long programme cannot
overflow an `i64`.

`crates/or_audio/src/device.rs` — `AudioDeviceOutput::open_at_speed`, with `open`
delegating at `RationalRate::ONE`. The speed reaches the clock through the output
rather than being stored beside it, so a reader cannot hold a clock that disagrees
with the one that was opened.

`crates/or_app_bridge/src/preview.rs` — the mixer renders programme and the
stretcher makes the device block; both gates that can start audio ask the same
question and neither asks about speed any more; a speed change closes the mixer
and the prepared tick reopens it.

## Proven on a real device

The clock was the part that could not be proven in a unit lane alone, because the
frames come from the sound card. A throwaway example opened the real device at
2×, pushed a tone, and read the clock for a second (the probe was deleted
afterwards; `cargo run -p or_audio --example devprobe`):

```
round=0 frames=6145    speed=2/1 timeline_s=0.2560
round=1 frames=12289   speed=2/1 timeline_s=0.5120
round=2 frames=17409   speed=2/1 timeline_s=0.7254
round=3 frames=23553   speed=2/1 timeline_s=0.9814
round=4 frames=29697   speed=2/1 timeline_s=1.2374
round=5 frames=35841   speed=2/1 timeline_s=1.4934
round=6 frames=41985   speed=2/1 timeline_s=1.7494
round=7 frames=48129   speed=2/1 timeline_s=2.0054
```

48 129 device frames reported 2.0054 s of timeline: the clock advances at the
stretched rate, on the real device, with the speed carried on the value.

## The lanes and what each one would catch

| lane | what a reversion does |
|---|---|
| `a_stretched_tone_keeps_its_pitch` | a resampler passes every length assertion and fails here |
| `a_faster_speed_shortens_the_audio`, `a_slower_speed_lengthens_the_audio` | a stretcher that ignored the ratio |
| `a_stretched_signal_keeps_its_level` | a constant normaliser instead of the weight that landed |
| `a_silent_channel_stays_silent` | a stretcher that mixed its channels |
| `a_stream_cut_anywhere_is_the_same_stream` | a version that resets alignment per block |
| `a_unity_speed_copies_its_input` | a version that runs the stretcher at 1× |
| `padding_the_stream_with_silence_delivers_every_frame` | the tail being silently dropped instead of faded |
| `a_speed_that_is_not_a_positive_number_is_refused` | a zero or negative hop |
| `a_stretched_clock_converts_at_the_speed_it_was_given`, `a_slowed_clock_…` | a clock that forgot the speed |
| `the_two_conversions_are_inverses_at_every_supported_speed` | either direction being "nearly right" |
| `a_prepared_tick_at_a_non_unit_speed_starts_the_mixer_the_same_way` | the 1×-only rule returning to one of the two sites |
| `a_speed_change_leaves_the_transport_playing` | a speed change that stops the preview |

## The mutants, and the one that survived

Seven changes were made to the shipped code, each restored afterwards:

| mutant | result |
|---|---|
| no alignment search (always take the ideal position) | pitch lane and padding lane RED |
| the ratio applied to the SYNTHESIS hop instead of the analysis hop | three length lanes RED |
| a constant normaliser instead of the accumulated weight | level lane RED |
| alignment reset on every block | block-independence lane RED |
| 1× is not a passthrough | unity lane RED |
| the similarity target is the previous grain rather than its continuation | three lanes RED |
| the similarity score uses one channel instead of the mono sum | **SURVIVED** |

The last one is an equivalent mutant and is recorded rather than papered over:
the score only decides WHICH grain start best continues the last one, and a
left-channel score picks a valid alignment position as well as a mono one does.
Nothing about the output is wrong when it changes, so no lane could honestly
catch it. What it does mean is that the mono sum is a cost decision rather than a
correctness one, and the doc comment says so.

The level lane (third row) did not exist when the mutant was first run — it
survived then, which is why the lane was written. That is the value of running the
mutants before believing the tests.

## A defect this increment found in itself

The first version of `set_speed` reopened the mixer inline. On this host that call
took long enough that a speed-change lane failed with two different symptoms: the
playhead had moved to the end of the programme, and the preview had stopped. The
cause was the device's five-second startup budget, spent synchronously inside the
call a slider drag makes. The reopen moved to the prepared tick, which is the path
that already registers audio after a frame is ready and does not block its caller.

The same failure exposed a second defect that had nothing to do with the speed:
`Transport::play` replays from zero when the playhead already sits on the last
frame — correct for a person pressing play there, wrong for a speed change, which
preserves the position by definition. `set_speed` now leaves an ended preview
stopped instead of rewinding it.

## A third defect this increment found in itself

The first version of `produce_audio` stopped at the end of the programme without
draining the stretcher. A stretcher necessarily holds back its last grain plus the
search reach — a grain with nothing after it cannot be aligned — so the tail of
every programme at a speed other than 1x was silently dropped. Measured through
the producer's own 250 ms block size (`/tmp/flushtest.rs`, throwaway):

```
speed=1.0 pushed_frames=144000 want=144000 short_by=0
speed=0.5 pushed_frames=283648 want=288000 short_by=4352
speed=2.0 pushed_frames=71168  want=72000  short_by=832
```

At 0.5x that is 90.7 ms of the programme the listener never hears; at 1x it is
zero, which is exactly why the defect survived the increment's own review.

`TimeStretcher::flush` feeds the search reach of silence through `process`, which
is the same path the padding lane already proves fades rather than clicks. The
producer calls it once after its loop. The lane
`a_flushed_stream_delivers_the_frames_an_unflushed_one_drops` asserts BOTH halves:
that the unflushed stream is short (so the lane is measuring the tail it exists to
measure) and that the flushed one reaches the frames the speed implies. Removing
`flush`'s call to `process` makes it red with
`at 0.5x a flushed stream must deliver 288000 frames, delivered 283648`.

## A fourth defect, found by asking what the push actually costs

The tail fix above made the next question obvious: what happens to a block that
is larger than the queue it is pushed into? `AudioProducer::try_push` requires the
WHOLE slice to fit. One programme block is 250 ms and the ring is 250 ms, so at
1× a block fits exactly — and at any speed below 1× the stretcher turns one
programme block into more than one device block.

Measured with the shipped sizes (`/tmp/ringstall.rs`, throwaway):

```
speed=1   one_block_emits=12000 frames ring_capacity=12000 -> ok after 1 attempt(s)
speed=0.5 one_block_emits=19456 frames ring_capacity=12000 -> Full after 5 attempts
speed=2   one_block_emits=5120  frames ring_capacity=12000 -> ok after 1 attempt(s)
```

So a preview slowed to 0.5× would have spun in the `Full` branch for the rest of
the programme, sleeping 2 ms at a time and delivering no audio at all. It is not a
stutter; it is silence with a busy thread, and no lane in the increment had asked,
because every lane tested the stretcher rather than the queue it feeds.

The producer now pushes `stretched.chunks(AUDIO_BUFFER_FRAMES * 2)` — ring-sized
pieces, in order — which cannot skip programme because every frame still goes in.
Two lanes pin it, because the relationship and the shipped code fail differently.
`a_slowed_block_is_larger_than_the_ring_that_must_hold_it` pins the relationship:
one slowed block exceeds the ring, ring-sized pieces sum to the whole block, and
reassembling them reproduces it byte for byte.

`a_slowed_block_is_pushed_into_a_ring_it_cannot_fit_whole` drives the SHIPPED
`push_stretched` — the function the producer now calls — against a real
`AudioProducer`, a real ring, and a real consumer draining it on another thread.
It first asserts that the block exceeds the ring (so it cannot pass on a speed
where the defect is invisible), then that the push finishes and every frame
arrives.

That lane needed one non-obvious thing to be honest: the push had to run on its
own thread with a deadline. The regression it exists for does not fail — it
BLOCKS. A lane that called the push inline would have hung the suite, which is
what the first version did; with the deadline it reports instead:
`a slowed block must be pushed in pieces the ring can hold; a push that cannot
finish is the defect this lane exists for`.

## The claims the feature left behind

Closing a gap does not close the sentences that described it. Grepping for the old
rule found it in six places, and one of them was not the same claim at all:

| where | what it said | verdict |
|---|---|---|
| `apps/or_app/lib/screens/editor_viewer_panel.dart` | "Audio plays at 1× only" in both speed menus | was true, now replaced |
| `crates/or_cli/src/main.rs` `--help` | "the mixer only plays a clip's audio **forwards** at 1x" | **false even before this round** |
| `docs/features/editing.md` | "the mixer only ever plays a clip's audio forwards at 1×" | same false half |
| `docs/features/preview-playback.md` | "Audio is mixed at 1×, so a speed other than 1× plays silently" | was true, now wrong |
| `docs/specs/features/effects-audio/spec.md` AC13 and the option-3 rationale | "the mixer walks a decoded window forwards at 1×" | same false half |

The CLI sentence was the interesting one, because the 1× was doing no work in it.
Reversal is picture-only for an independent reason — the mixer walks a decoded
window forward, so a backwards picture cannot carry a forward soundtrack — and
that reason holds at every rate. The `1×` was tacked on to the same clause and made
the whole sentence false the moment the mixer learned to resample at a clip's own
rate, which it had already done: measured here, a clip at `2/1` exports
3.000000 s of audio from a 6.000000 s source. So the false half was wrong in a way
that had nothing to do with this increment, and it had been sitting in `--help`
where a person would read it before touching a reverse.

All four were corrected to state the actual reason. What is left saying `1×` is
the passthrough rule, which is true: at exactly 1× the stretcher copies its input.

## Pacing at a speed, and the drift the benchmark was measuring wrong

The increment changed what the playhead does at a speed, so the pacing gate had to
look at a speed — and it could not, because `preview_playback_benchmark` played at
1× only. `OR_PREVIEW_BENCH_SPEED` now applies a speed through `set_speed` before
the run, and drift is measured against `elapsed × speed` rather than against wall
time.

The first run at 0.5× reported a suspiciously exact drift: 48.0 ms mean, 48.0 p95,
48.0 max — the same number three ways. Drift that is not distributed is not drift,
it is an offset. The offset was the difference the speed change itself makes: the
benchmark read its origin BEFORE `set_speed`, which pauses at the master clock and
resumes from where it paused. Re-reading the origin after the change collapsed it
to 2.6/1.6 ms at 0.5× and 9.4/8.1 ms at 2×.

Final measurements on the Debian host, 1280×720 24 fps, three seconds per row:

```
speed  row           presented  expected  dropped  late  drift_mean  drift_p95
1      cold-start           71      71.6        0     0        22.8       32.6
1      warm-middle          35      36.0        0     0        18.5       28.0
0.5    cold-start           36      36.0        0     0         2.6        2.6
0.5    warm-middle          35      36.0        0     0         1.6        1.6
2      cold-start           70      71.2        0     0         9.4        9.4
2      warm-middle          34      35.2        0     0         8.1        7.9
```

Every speed paced correctly — no dropped frames, no late ticks, presented within
one frame of expected. The 1× rows are the ones this page cannot explain: 18–23 ms
of drift at 1× against 1.6–2.6 ms at 0.5× is the ordinary cold-start behaviour the
existing P1 record already carries (tick p95 4.4 ms, drift p95 28–32 ms), not a
consequence of the stretcher, and it is reported here rather than smoothed over.

## What this does NOT establish

- The stretcher is not a studio time-stretch. WSOLA is transparent on speech and
  on sustained material; on a percussive transient at 0.25× it will smear, and no
  lane here measures that.
- The search reach is 5.3 ms, and the boundary it buys was MEASURED rather than
  guessed: 100, 150, 190 and 300 Hz all keep their pitch to within 0.1 % at 0.5×,
  and below that the aligner locks onto a harmonic instead of the period — 80 Hz
  measures 86.5 Hz, 60 Hz measures 56.3 Hz. A wider search was tried and is worse,
  not better: at reach 512 both came out at exactly half their input (29.96 and
  39.95 Hz), because a search wide enough to reach the period also reaches the
  next one down. A very deep voice is therefore outside what this processor
  serves, and the module doc says so.
- The preview is the only caller. Export renders at 1× by definition, so the
  stretcher is deliberately absent from the export path.
- Nothing here measures what the stretcher costs while the picture is also being
  composited — the real-time factor above is the audio path alone, on an idle
  machine.

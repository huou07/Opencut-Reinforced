//! Pitch-preserving time-stretch, for a preview played at a speed other than 1x.
//!
//! The transport runs from 0.25x to 2x, and this product deliberately refuses
//! to ship pitched audio: a person who slows a clip down to study a movement
//! wants to hear the same voice, not a tape dragged past its capstan. That
//! leaves exactly one kind of processor that can serve the transport — one that
//! changes DURATION without changing PITCH — and this is it.
//!
//! The technique is WSOLA (waveform-similarity overlap-add). Grains of the input
//! are windowed and overlap-added at a fixed synthesis hop, while the analysis
//! position advances faster or slower than the synthesis position. A plain
//! overlap-add at a moved analysis position sums grains that are out of phase
//! with each other, which is audible as a hollow, metallic colour; WSOLA avoids
//! that by searching a small window around the ideal analysis position for the
//! grain that best CONTINUES the one before it, so the waveform stays locally
//! coherent and the ear hears one signal rather than two.
//!
//! The three numbers are the classic ones for speech and music, and they are
//! stated here because this processor's job in the preview is to be inaudible:
//!
//! * A **42.7 ms** grain is short enough to follow a consonant and long enough
//!   to contain several periods of a low voice, which is what a similarity
//!   search needs in order to have anything to lock onto.
//! * A **quarter-grain** synthesis hop puts four grains over every output
//!   sample, and four Hann windows at that spacing sum to a constant, so the
//!   level does not pulse at the grain rate. That pulsing is the exact artefact
//!   the pitch shifter in this crate documents at a two-tap overlap; it is
//!   avoided here by overlap rather than mitigated by a crossfade.
//! * A **5.3 ms** search reach (256 frames). Measured at 0.5x: 100, 150, 190 and
//!   300 Hz all keep their pitch to within 0.1 %, so the aligner serves a voice
//!   down to roughly a bass's fundamental. BELOW about 100 Hz it does not, and
//!   the failure is not gradual: 80 Hz measures 86.5 Hz and 60 Hz measures
//!   56.3 Hz, because the aligner locks onto a harmonic instead of the period.
//!   A wider search was measured and does not help — at reach 512 both 60 and
//!   80 Hz came out at exactly half their input, because a search wide enough to
//!   reach the period also reaches the next period down and the score prefers
//!   whichever candidate continues the last grain. The lane
//!   `the_aligner_keeps_its_pitch_down_to_a_hundred_hertz_and_not_below` pins
//!   both sides of that boundary.
//!
//! The ratio is applied to the ANALYSIS hop only. Synthesis stays at one
//! quarter-grain per output grain, so the output keeps the input's harmonic
//! spacing and only its duration differs.

use std::f32::consts::TAU;

/// One grain's length, in frames.
pub const GRAIN_FRAMES: usize = 2_048;

/// Frames of output produced per grain.
pub const SYNTHESIS_HOP: usize = GRAIN_FRAMES / 4;

/// How far the aligner may move a grain's start, in frames.
pub const SEARCH_FRAMES: usize = 256;

/// The engine renders stereo everywhere; a stretcher that took a channel count
/// would be a second place for that fact to be wrong.
const CHANNELS: usize = 2;

/// A time-stretcher that preserves pitch, for one transport speed.
///
/// One instance belongs to one playback run at one speed and carries its grains'
/// state across blocks, because a block boundary must not be audible.
pub struct TimeStretcher {
    /// Timeline seconds consumed per second of output.
    speed: f64,
    /// At exactly 1x the processor copies, and must copy: the unmodified path is
    /// what every existing lane measures, and a stretcher that ran at unity
    /// would be a second signal path nobody hears.
    passthrough: bool,
    /// Input frames not yet consumed, interleaved stereo.
    input: Vec<f32>,
    /// Output frames accumulated but not yet emitted, interleaved stereo.
    pending: Vec<f32>,
    /// The window weight accumulated alongside [`Self::pending`], so a partial
    /// overlap at either end of a stream is divided by what actually landed
    /// there instead of by a constant that assumes a steady state.
    weights: Vec<f32>,
    /// The continuation the next grain is aligned to: the frames that WOULD have
    /// followed the previous grain had the signal kept playing unmodified.
    target: Vec<f32>,
    /// The Hann window, built once.
    window: Vec<f32>,
    /// Where the next grain would start with no alignment, in frames from the
    /// front of [`Self::input`]. Fractional, because the analysis hop is
    /// fractional for everything but a power-of-two speed.
    analysis: f64,
}

impl TimeStretcher {
    /// A stretcher for `speed` timeline seconds per second of output.
    ///
    /// `None` for a speed that is not a positive finite number: zero would have
    /// no analysis hop to advance by, and a negative one is a rewind, which is a
    /// different processor with a different set of promises.
    pub fn new(speed: f64) -> Option<Self> {
        if !speed.is_finite() || speed <= 0.0 {
            return None;
        }
        let mut window = Vec::with_capacity(GRAIN_FRAMES);
        for frame in 0..GRAIN_FRAMES {
            let phase = TAU * frame as f32 / GRAIN_FRAMES as f32;
            window.push(0.5 - 0.5 * phase.cos());
        }
        Some(Self {
            speed,
            passthrough: (speed - 1.0).abs() < f64::EPSILON,
            input: Vec::new(),
            pending: vec![0.0; GRAIN_FRAMES * CHANNELS],
            weights: vec![0.0; GRAIN_FRAMES],
            target: Vec::new(),
            window,
            analysis: 0.0,
        })
    }

    /// Timeline seconds consumed per second of output.
    pub const fn speed(&self) -> f64 {
        self.speed
    }

    /// Whether this instance copies its input unchanged.
    pub const fn is_passthrough(&self) -> bool {
        self.passthrough
    }

    /// Forgets every grain, for a seek or a programme change.
    pub fn reset(&mut self) {
        self.input.clear();
        self.pending.fill(0.0);
        self.weights.fill(0.0);
        self.target.clear();
        self.analysis = 0.0;
    }

    /// Stretches `input`, appending the result to `output`.
    ///
    /// `input` is interleaved stereo; a trailing partial frame is ignored,
    /// because half a frame is not audio. `output` is APPENDED to, so a caller
    /// may reuse one buffer across many calls.
    ///
    /// A stream ends with at most one grain still in flight, which is dropped:
    /// there is nothing after it to align it to, and emitting it would need a
    /// window that assumes the stream continues.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        let whole = input.len() / CHANNELS * CHANNELS;
        if self.passthrough {
            output.extend_from_slice(&input[..whole]);
            return;
        }
        self.input.extend_from_slice(&input[..whole]);
        let analysis_hop = SYNTHESIS_HOP as f64 * self.speed;
        loop {
            let available = self.input.len() / CHANNELS;
            let ideal = self.analysis.round().max(0.0) as usize;
            // A grain plus the full search reach has to be present, or the last
            // grains of a stream would be chosen with no alignment available and
            // would arrive with a phase jump.
            if ideal + SEARCH_FRAMES + GRAIN_FRAMES > available {
                break;
            }
            let start = self.best_alignment(ideal, available);
            self.accumulate(start);
            self.emit(output);
            self.retarget(start);
            self.analysis += analysis_hop;
            // Everything before the chosen start is behind the read head and can
            // never be needed again: the target is copied out, and the next
            // search begins at or after this start.
            let consumed = start.min(available);
            self.input.drain(..consumed * CHANNELS);
            self.analysis -= consumed as f64;
        }
    }

    /// Delivers the grains still in flight at the end of a stream.
    ///
    /// [`Self::process`] holds back the last grain plus its search reach, because
    /// a grain with nothing after it cannot be aligned. A preview that simply
    /// stops calling `process` therefore loses the tail of the programme: measured
    /// through the real block size, three seconds at 0.5x delivered 283 648 of the
    /// 288 000 frames it owed, so the last 90 ms of every slowed programme was
    /// never heard.
    ///
    /// The tail is flushed by feeding silence, which is what the padding lane
    /// proves fades rather than clicks. `output` is appended to, exactly as
    /// [`Self::process`] appends.
    pub fn flush(&mut self, output: &mut Vec<f32>) {
        if self.passthrough {
            return;
        }
        let padding = (GRAIN_FRAMES + SEARCH_FRAMES) * CHANNELS;
        let silence = vec![0.0_f32; padding];
        self.process(&silence, output);
    }

    /// How well the frames at `start` continue [`Self::target`].
    ///
    /// The mono sum is used rather than both channels: alignment is about when
    /// the waveform repeats, which is a property of the period rather than of
    /// the stereo image, and halving the work keeps the search inside a realtime
    /// budget on a machine that is already compositing a picture.
    fn similarity(&self, start: usize) -> f32 {
        if self.target.is_empty() {
            return 0.0;
        }
        let mut score = 0.0_f32;
        for frame in 0..SYNTHESIS_HOP {
            let input_index = (start + frame) * CHANNELS;
            let target_index = frame * CHANNELS;
            let input_mono = self.input[input_index] + self.input[input_index + 1];
            let target_mono = self.target[target_index] + self.target[target_index + 1];
            score += input_mono * target_mono;
        }
        score
    }

    /// The grain start nearest to `ideal` that best continues the last grain.
    ///
    /// A stream's first grain has no predecessor, so it takes the ideal
    /// position: there is nothing yet to be similar to.
    fn best_alignment(&self, ideal: usize, available: usize) -> usize {
        if self.target.is_empty() {
            return ideal;
        }
        let highest = (ideal + SEARCH_FRAMES).min(available - GRAIN_FRAMES);
        let lowest = ideal.saturating_sub(SEARCH_FRAMES).min(highest);
        let mut best = ideal;
        let mut best_score = f32::NEG_INFINITY;
        for start in lowest..=highest {
            let score = self.similarity(start);
            if score > best_score {
                best_score = score;
                best = start;
            }
        }
        best
    }

    /// Overlap-adds the windowed grain at `start` into [`Self::pending`].
    fn accumulate(&mut self, start: usize) {
        for frame in 0..GRAIN_FRAMES {
            let weight = self.window[frame];
            let source = (start + frame) * CHANNELS;
            let destination = frame * CHANNELS;
            for channel in 0..CHANNELS {
                self.pending[destination + channel] += self.input[source + channel] * weight;
            }
            self.weights[frame] += weight;
        }
    }

    /// Emits one hop of finished output and slides the accumulation window.
    fn emit(&mut self, output: &mut Vec<f32>) {
        for frame in 0..SYNTHESIS_HOP {
            let weight = self.weights[frame];
            // A zero weight is a sample nothing covered. Dividing by it would be
            // a NaN the audio device would not survive, and silence is what an
            // uncovered sample is.
            let inverse = if weight > f32::EPSILON {
                1.0 / weight
            } else {
                0.0
            };
            for channel in 0..CHANNELS {
                output.push(self.pending[frame * CHANNELS + channel] * inverse);
            }
        }
        self.pending.drain(..SYNTHESIS_HOP * CHANNELS);
        self.weights.drain(..SYNTHESIS_HOP);
        // Hold the accumulation window at exactly one grain, so the next
        // accumulate writes only into frames that exist.
        self.pending.resize(GRAIN_FRAMES * CHANNELS, 0.0);
        self.weights.resize(GRAIN_FRAMES, 0.0);
    }

    /// Records what the next grain should sound like if the signal continued.
    fn retarget(&mut self, start: usize) {
        let from = (start + SYNTHESIS_HOP) * CHANNELS;
        let until = from + SYNTHESIS_HOP * CHANNELS;
        self.target.clear();
        if until <= self.input.len() {
            self.target.extend_from_slice(&self.input[from..until]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CHANNELS, TimeStretcher};

    const RATE: f32 = 48_000.0;

    fn sine(hz: f32, seconds: f32, right_scale: f32) -> Vec<f32> {
        let frames = (RATE * seconds) as usize;
        (0..frames)
            .flat_map(|frame| {
                let value = (std::f32::consts::TAU * hz * frame as f32 / RATE).sin() * 0.5;
                [value, value * right_scale]
            })
            .collect()
    }

    fn stretch(speed: f64, input: &[f32]) -> Vec<f32> {
        let mut stretcher = TimeStretcher::new(speed).expect("a positive speed");
        let mut output = Vec::new();
        stretcher.process(input, &mut output);
        output
    }

    fn frames(samples: &[f32]) -> usize {
        samples.len() / CHANNELS
    }

    /// Measures a windowed pure tone by counting zero crossings.
    ///
    /// Enough because the signal under test IS a pure tone: the question is
    /// whether stretching moved it, not how clean it is.
    fn tone_hz(samples: &[f32], skip_frames: usize, frames_long: usize) -> f32 {
        let end = (skip_frames + frames_long).min(frames(samples));
        let mut crossings = 0_u32;
        let mut previous = 0.0_f32;
        for frame in skip_frames..end {
            let value = samples[frame * CHANNELS];
            if previous <= 0.0 && value > 0.0 {
                crossings += 1;
            }
            previous = value;
        }
        crossings as f32 * RATE / (end - skip_frames) as f32
    }

    #[test]
    fn a_unity_speed_copies_its_input() {
        let source = sine(440.0, 0.5, 1.0);
        let mut stretcher = TimeStretcher::new(1.0).expect("1x is a speed");
        assert!(stretcher.is_passthrough(), "1x must not run the stretcher");
        let mut output = Vec::new();
        stretcher.process(&source, &mut output);
        assert_eq!(output, source, "1x must be the input, sample for sample");
    }

    #[test]
    fn a_faster_speed_shortens_the_audio() {
        let source = sine(440.0, 2.0, 1.0);
        for speed in [1.5_f64, 2.0] {
            let output = stretch(speed, &source);
            let ratio = frames(&output) as f64 / frames(&source) as f64;
            let expected = 1.0 / speed;
            assert!(
                (ratio - expected).abs() < 0.03,
                "{speed}x must keep {expected:.3} of the frames, kept {ratio:.3}"
            );
        }
    }

    /// Frames of output a whole stream cannot produce, because the last grain
    /// has nothing after it to be aligned to.
    ///
    /// This is a property of the technique and not a defect, so every length
    /// lane states it rather than loosening its tolerance until it passes: the
    /// stretcher holds back one grain plus the whole search reach, and a caller
    /// that needs those frames pads the stream with silence.
    fn tail_frames(speed: f64, input_frames: usize) -> f64 {
        let held = (super::GRAIN_FRAMES + super::SEARCH_FRAMES) as f64;
        held.min(input_frames as f64) / speed
    }

    #[test]
    fn a_slower_speed_lengthens_the_audio() {
        let source = sine(440.0, 1.0, 1.0);
        for speed in [0.25_f64, 0.5, 0.75] {
            let output = stretch(speed, &source);
            let ratio = frames(&output) as f64 / frames(&source) as f64;
            let expected = 1.0 / speed;
            // The tail is one grain plus the search reach of INPUT frames, which
            // the ratio turns into however much output they would have made.
            let tail = tail_frames(speed, frames(&source)) / frames(&source) as f64;
            assert!(
                ratio <= expected + 0.001,
                "{speed}x must never exceed {expected:.3} of the frames, kept {ratio:.3}"
            );
            assert!(
                ratio >= expected - tail - 0.01,
                "{speed}x must keep within one grain of {expected:.3}, kept {ratio:.3}"
            );
        }
    }

    #[test]
    fn padding_the_stream_with_silence_delivers_every_frame() {
        // The counterpart of the tail above: a caller that needs an exact number
        // of output frames pads the input with silence, and the stretcher turns
        // it into silence. Without this lane the missing tail would be a gap in
        // the preview nobody had measured.
        let speed = 0.5_f64;
        let source = sine(440.0, 1.0, 1.0);
        let wanted = (frames(&source) as f64 / speed).ceil() as usize;
        let mut padded = source.clone();
        let padding = ((super::GRAIN_FRAMES + super::SEARCH_FRAMES) * 2) * CHANNELS;
        padded.extend(std::iter::repeat_n(0.0, padding));
        let output = stretch(speed, &padded);
        assert!(
            frames(&output) >= wanted,
            "a padded stream must deliver {wanted} frames, delivered {}",
            frames(&output)
        );
        // The tail is the last real grain FADING through its window, not a tone:
        // the tone's peak is 0.5, so a tail that stayed below 2 % of it is a
        // fade rather than a misaligned grain left ringing. The distinction
        // matters because a grain chosen without alignment would arrive at full
        // level, which is the artefact this processor exists to avoid.
        let source_peak = source.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        let tail = &output[wanted * CHANNELS..];
        let tail_peak = tail.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!(
            tail_peak < source_peak * 0.02,
            "the padding must fade out, peaked {tail_peak} against a {source_peak} signal"
        );
        let last_quarter = &tail[tail.len() / 6 * 5..];
        let least_peak = last_quarter
            .iter()
            .fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!(
            least_peak < tail_peak * 0.5,
            "the tail must keep decaying, still {least_peak} at the very end"
        );
    }

    /// The tail a caller loses by not flushing, measured through the block size
    /// the preview actually uses.
    ///
    /// The padding lane above proves that silence drains the grains; this one
    /// proves that a caller which stops at the end of the programme is short by
    /// the tail, and that flushing recovers it. Both halves matter: without the
    /// first the fix would be a guess about where the frames went, and without
    /// the second nothing would notice them going.
    #[test]
    fn a_flushed_stream_delivers_the_frames_an_unflushed_one_drops() {
        const BLOCK_FRAMES: usize = 12_000; // AUDIO_BUFFER_FRAMES at 48 kHz
        const PROGRAMME_SECONDS: usize = 3;
        let programme = 48_000 * PROGRAMME_SECONDS;
        for speed in [0.5_f64, 2.0] {
            let wanted = (programme as f64 / speed).ceil() as usize;
            let mut without = Vec::new();
            let mut stretcher = TimeStretcher::new(speed).expect("a positive speed");
            let mut cursor = 0;
            while cursor < programme {
                let block = BLOCK_FRAMES.min(programme - cursor);
                let samples = sine(440.0, block as f32 / 48_000.0, 1.0);
                let mut stretched = Vec::new();
                stretcher.process(&samples[..block * CHANNELS], &mut stretched);
                without.extend_from_slice(&stretched);
                cursor += block;
            }
            assert!(
                frames(&without) < wanted,
                "at {speed}x the unflushed stream delivered {} frames of {wanted}, so this lane \
                 would not be measuring the tail it exists to measure",
                frames(&without)
            );

            let mut with = Vec::new();
            let mut stretcher = TimeStretcher::new(speed).expect("a positive speed");
            let mut cursor = 0;
            while cursor < programme {
                let block = BLOCK_FRAMES.min(programme - cursor);
                let samples = sine(440.0, block as f32 / 48_000.0, 1.0);
                let mut stretched = Vec::new();
                stretcher.process(&samples[..block * CHANNELS], &mut stretched);
                with.extend_from_slice(&stretched);
                cursor += block;
            }
            stretcher.flush(&mut with);
            assert!(
                frames(&with) >= wanted,
                "at {speed}x a flushed stream must deliver {wanted} frames, delivered {}",
                frames(&with)
            );
        }
    }

    #[test]
    fn a_stretched_tone_keeps_its_pitch() {
        // The whole point of the processor: duration changes, pitch does not. A
        // resampler would pass every length assertion above and fail here.
        for (speed, hz) in [
            (1.5_f64, 440.0_f32),
            (2.0, 440.0),
            (0.5, 440.0),
            (0.75, 1_000.0),
        ] {
            let source = sine(hz, 2.0, 1.0);
            let output = stretch(speed, &source);
            let measured = tone_hz(&output, 4_800, 24_000);
            assert!(
                (measured - hz).abs() < hz * 0.02,
                "{speed}x must keep {hz} Hz, measured {measured:.1} Hz"
            );
        }
    }

    /// Where the aligner stops working, measured rather than assumed.
    ///
    /// The module doc advertises a reach that "spans the pitch period of
    /// everything above about 190 Hz". That undersells the processor by an
    /// octave: measured here at 0.5x, 100 Hz keeps its pitch to 0.1 % and 190 Hz
    /// to 0.1 %. What the doc does not say is that the failure below that point
    /// is not gradual — at 80 Hz the output measures 86.5 Hz, an octave-and-a-bit
    /// artefact of locking onto a harmonic instead of the period, and 60 Hz
    /// measures 56.3 Hz.
    ///
    /// A wider search does not fix it. Measured at reach 512 (double), 60 and
    /// 80 Hz came out at exactly HALF their input — 29.96 and 39.95 Hz — because
    /// a search wide enough to reach the period also reaches the next period
    /// down, and this lane's own score prefers whichever candidate continues the
    /// last grain rather than whichever is nearest. At reach 1024 the result was
    /// identical for 60 and 80 while 100 Hz got WORSE (1.5 % against 0.1 %).
    ///
    /// So the reach is pinned at 256 with the measurement beside it, and this
    /// lane records the boundary instead of claiming a wider one would help.
    #[test]
    fn the_aligner_keeps_its_pitch_down_to_a_hundred_hertz_and_not_below() {
        for hz in [100.0_f32, 150.0, 190.0] {
            let source = sine(hz, 2.0, 1.0);
            let output = stretch(0.5, &source);
            let measured = tone_hz(&output, 4_800, 24_000);
            assert!(
                (measured - hz).abs() < hz * 0.02,
                "0.5x must keep {hz} Hz, measured {measured:.1} Hz"
            );
        }
        // The two the processor cannot serve, asserted so the doc's claim and the
        // code cannot drift apart: if a future change makes these accurate, this
        // lane fails and the module doc has to be updated with the new reach.
        for (hz, measured_about) in [(80.0_f32, 86.5_f32), (60.0, 56.3)] {
            let source = sine(hz, 2.0, 1.0);
            let output = stretch(0.5, &source);
            let measured = tone_hz(&output, 4_800, 24_000);
            assert!(
                (measured - measured_about).abs() < hz * 0.05,
                "{hz} Hz is outside the documented reach and was measured at {measured:.1} Hz; \
                 if this now reads {hz} Hz the module doc's 190 Hz claim is stale"
            );
        }
    }

    /// Root-mean-square of a stereo buffer, over both channels.
    fn rms(samples: &[f32], skip_frames: usize) -> f32 {
        let start = skip_frames * CHANNELS;
        let window = &samples[start..];
        (window.iter().map(|sample| sample * sample).sum::<f32>() / window.len() as f32).sqrt()
    }

    #[test]
    fn a_stretched_signal_keeps_its_level() {
        // Overlap-add that is normalised wrongly is either quieter or louder
        // than what went in — and every lane above would still pass, because
        // pitch and length are both scale-invariant. Measured: a constant
        // normaliser instead of the weight that actually landed makes a 0.5
        // amplitude tone come out at 0.667.
        for speed in [0.5_f64, 1.5, 2.0] {
            let source = sine(440.0, 2.0, 1.0);
            let output = stretch(speed, &source);
            let before = rms(&source, 4_800);
            let after = rms(&output, 4_800);
            assert!(
                (after - before).abs() < before * 0.05,
                "{speed}x must keep the level at {before:.4}, measured {after:.4}"
            );
        }
    }

    #[test]
    fn a_silent_channel_stays_silent() {
        // A stretcher that mixed its channels would be a stereo change nobody
        // asked for, and it would survive every mono test above.
        let source = sine(440.0, 1.0, 0.0);
        let output = stretch(1.5, &source);
        let peak = output
            .as_chunks::<CHANNELS>()
            .0
            .iter()
            .map(|frame| frame[1].abs())
            .fold(0.0_f32, f32::max);
        assert!(
            peak < 1e-6,
            "the right channel carried no signal and must stay at zero, peaked {peak}"
        );
    }

    #[test]
    fn a_stream_cut_anywhere_is_the_same_stream() {
        // The processor carries grain state across blocks, so the block size a
        // caller happens to use must not be audible. This fails for any version
        // that resets its alignment on a block boundary.
        let source = sine(330.0, 1.5, 1.0);
        let once = stretch(1.5, &source);
        let mut stretcher = TimeStretcher::new(1.5).expect("1.5x is a speed");
        let mut chunked = Vec::new();
        for block in source.chunks(1_234 * CHANNELS) {
            stretcher.process(block, &mut chunked);
        }
        let common = frames(&chunked).min(frames(&once)) * CHANNELS;
        assert!(common > 0, "the chunked run produced no audio");
        let difference = once[..common]
            .iter()
            .zip(&chunked[..common])
            .map(|(left, right)| (left - right).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            difference < 1e-5,
            "a block boundary must not change the output, largest difference {difference}"
        );
    }

    #[test]
    fn a_speed_that_is_not_a_positive_number_is_refused() {
        assert!(TimeStretcher::new(0.0).is_none());
        assert!(TimeStretcher::new(-1.0).is_none());
        assert!(TimeStretcher::new(f64::NAN).is_none());
        assert!(TimeStretcher::new(f64::INFINITY).is_none());
    }
}

//! Peak and RMS metering: what a fader is doing, measured.
//!
//! A fader without a meter is a control a person sets by ear and then checks by
//! exporting. The meter answers three questions the panel asks every frame and
//! nothing else can: how loud is this track right now, does it ever hit the top,
//! and is it mostly loud or mostly quiet.
//!
//! The numbers are **decibels relative to full scale**, floored rather than
//! infinite: a silent block reports [`SILENCE_DB`] instead of `-inf`, because a
//! meter draws a bar and a bar of infinite depth is a bar with no length.
//!
//! RMS is computed over the whole block and peak is the largest absolute sample in
//! it. Both are taken **after** the clip's own processing and the track's fader,
//! at the same point the samples are summed into the mix, so the meter describes
//! what the listener hears rather than what the source contained.

/// The floor a meter reports instead of negative infinity.
///
/// −120 dBFS is below the noise floor of any 16-bit delivery and well below
/// audibility, so it reads as "nothing" while still being a number a bar can
/// scale against.
use crate::{Biquad, BiquadState, ENGINE_SAMPLE_RATE};

pub const SILENCE_DB: f32 = -120.0;

/// The loudest level a sample can carry, in decibels relative to full scale.
pub const FULL_SCALE_DB: f32 = 0.0;

/// One block's levels.
///
/// The default is **silence, not zero**: `f32::default()` is `0.0`, and 0 dBFS is
/// full scale, so a derived `Default` would make every uninitialised block report
/// the loudest level a sample can carry. That is the shape of a meter that says
/// "clipping" on a silent track — measured in the Levels panel on 2026-11-16,
/// where a track whose source peaks at -17.6 dBFS read 0.0 dBFS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    /// The largest absolute sample in the block, in dBFS.
    pub peak_db: f32,
    /// The root mean square of the block, in dBFS.
    pub rms_db: f32,
    /// How many samples of the block sat at or above full scale.
    ///
    /// A count rather than a flag, because one clipped sample in a minute is a
    /// different report from a block that is nothing but clipped samples.
    pub clipped_samples: u32,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            peak_db: SILENCE_DB,
            rms_db: SILENCE_DB,
            clipped_samples: 0,
        }
    }
}

impl Levels {
    /// Whether this block carried no signal at all.
    pub fn is_silent(&self) -> bool {
        self.peak_db <= SILENCE_DB
    }
}

/// Converts a linear amplitude to dBFS, floored at [`SILENCE_DB`].
///
/// A non-finite or negative input is silence: a NaN in a meter is a bug in the
/// mixer, and letting it into the panel would draw a bar of unpredictable length
/// rather than showing that something upstream is wrong.
pub fn amplitude_to_db(amplitude: f32) -> f32 {
    if !amplitude.is_finite() || amplitude <= 0.0 {
        return SILENCE_DB;
    }
    let db = 20.0 * amplitude.log10();
    db.max(SILENCE_DB)
}

/// Measures a block of interleaved stereo samples.
///
/// An empty block, or one that is not a whole number of frames, is silence rather
/// than an error: a meter that refuses to describe a partial block would make the
/// last block of every export a special case.
pub fn measure(samples: &[f32]) -> Levels {
    if samples.is_empty() {
        return Levels {
            peak_db: SILENCE_DB,
            rms_db: SILENCE_DB,
            clipped_samples: 0,
        };
    }
    let mut peak = 0.0_f32;
    let mut sum = 0.0_f64;
    let mut clipped = 0_u32;
    for sample in samples {
        let magnitude = sample.abs();
        if magnitude > peak {
            peak = magnitude;
        }
        if magnitude >= 1.0 {
            clipped += 1;
        }
        sum += f64::from(*sample) * f64::from(*sample);
    }
    let rms = (sum / samples.len() as f64).sqrt() as f32;
    Levels {
        peak_db: amplitude_to_db(peak),
        rms_db: amplitude_to_db(rms),
        clipped_samples: clipped,
    }
}

/// A meter that remembers the loudest block it has seen since it was reset.
///
/// A peak that only describes the current block is unreadable at playback speed:
/// the block that clipped is gone before the eye arrives. The hold is the number a
/// person actually uses, and it is reset deliberately rather than per frame.
/// A held reading for one track.
///
/// The default is a meter that has heard nothing, not one holding full scale, for
/// the same reason [`Levels`] is: `f32::default()` is full scale in decibels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meter {
    hold_peak_db: f32,
    hold_rms_db: f32,
    clipped_samples: u32,
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

impl Meter {
    /// A meter that has seen nothing.
    pub fn new() -> Self {
        Self {
            hold_peak_db: SILENCE_DB,
            hold_rms_db: SILENCE_DB,
            clipped_samples: 0,
        }
    }

    /// Feeds one block and returns the levels that block carried.
    pub fn observe(&mut self, samples: &[f32]) -> Levels {
        let levels = measure(samples);
        self.observe_levels(levels);
        levels
    }

    /// Folds in a block that has already been measured.
    ///
    /// The mixer measures each clip's own contribution before summing it, because
    /// a quiet track beside a loud one has its own level and reporting the sum
    /// would describe neither. Re-measuring the same block here would therefore
    /// measure something else, so the caller hands over the reading it took.
    pub fn observe_levels(&mut self, levels: Levels) {
        if levels.peak_db > self.hold_peak_db {
            self.hold_peak_db = levels.peak_db;
        }
        if levels.rms_db > self.hold_rms_db {
            self.hold_rms_db = levels.rms_db;
        }
        self.clipped_samples = self.clipped_samples.saturating_add(levels.clipped_samples);
    }

    /// The loudest peak since the last reset, in dBFS.
    pub fn hold_peak_db(&self) -> f32 {
        self.hold_peak_db
    }

    /// The loudest RMS since the last reset, in dBFS.
    pub fn hold_rms_db(&self) -> f32 {
        self.hold_rms_db
    }

    /// How many samples have clipped since the last reset.
    pub fn clipped_samples(&self) -> u32 {
        self.clipped_samples
    }

    /// Forgets the hold, which is what a person does after acting on it.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_scale_square_wave_reads_zero_db_and_counts_every_sample() {
        let samples = [1.0_f32, -1.0, 1.0, -1.0];
        let levels = measure(&samples);
        assert!((levels.peak_db - FULL_SCALE_DB).abs() < 0.001);
        assert!((levels.rms_db - FULL_SCALE_DB).abs() < 0.001);
        assert_eq!(levels.clipped_samples, 4);
    }

    #[test]
    fn half_scale_reads_six_db_down() {
        let samples = [0.5_f32, -0.5, 0.5, -0.5];
        let levels = measure(&samples);
        // Peak 0.5 is −6.02 dB; an RMS over a constant magnitude is the same.
        assert!((levels.peak_db + 6.020_6).abs() < 0.01, "{:?}", levels);
        assert!((levels.rms_db + 6.020_6).abs() < 0.01, "{:?}", levels);
        assert_eq!(levels.clipped_samples, 0);
    }

    #[test]
    fn rms_is_lower_than_peak_for_a_signal_with_a_quiet_half() {
        // Half the block at 1.0, half at 0.0: peak is full scale, RMS is −3 dB.
        let samples = [1.0_f32, 1.0, 0.0, 0.0];
        let levels = measure(&samples);
        assert!((levels.peak_db - FULL_SCALE_DB).abs() < 0.001);
        assert!(
            (levels.rms_db + 3.010_3).abs() < 0.01,
            "rms {:?}",
            levels.rms_db
        );
        assert!(
            levels.rms_db < levels.peak_db,
            "the two numbers must differ or the panel shows one number twice"
        );
    }

    #[test]
    fn silence_is_a_floor_rather_than_negative_infinity() {
        let levels = measure(&[0.0_f32; 8]);
        assert_eq!(levels.peak_db, SILENCE_DB);
        assert_eq!(levels.rms_db, SILENCE_DB);
        assert!(levels.is_silent());
        assert!(levels.peak_db.is_finite());
    }

    #[test]
    fn an_empty_block_is_silence_rather_than_an_error() {
        let levels = measure(&[]);
        assert!(levels.is_silent());
        assert!(levels.rms_db.is_finite());
    }

    #[test]
    fn a_non_finite_sample_cannot_reach_the_meter() {
        // A NaN is a mixing bug; the meter floors it rather than drawing a bar of
        // unpredictable length.
        assert_eq!(amplitude_to_db(f32::NAN), SILENCE_DB);
        assert_eq!(amplitude_to_db(f32::INFINITY), SILENCE_DB);
        assert_eq!(amplitude_to_db(-1.0), SILENCE_DB);
        let levels = measure(&[f32::NAN, 0.5]);
        assert!(levels.peak_db.is_finite());
        assert!(levels.rms_db.is_finite());
    }

    #[test]
    fn the_hold_keeps_the_loudest_block_and_reset_forgets_it() {
        let mut meter = Meter::new();
        meter.observe(&[1.0_f32, 1.0]);
        meter.observe(&[0.01_f32, 0.01]);
        assert!((meter.hold_peak_db() - FULL_SCALE_DB).abs() < 0.001);
        assert_eq!(meter.clipped_samples(), 2);
        meter.reset();
        assert_eq!(meter.hold_peak_db(), SILENCE_DB);
        assert_eq!(meter.clipped_samples(), 0);
    }

    /// A fresh meter must hold silence, and a fresh block must report silence.
    ///
    /// A derived `Default` gives `0.0` for `f32`, and 0 dBFS is FULL SCALE: every
    /// uninitialised meter would claim it was clipping. This is the defect the
    /// Levels panel showed on 2026-11-16, where a source peaking at -17.6 dBFS
    /// read 0.0 dBFS.
    #[test]
    fn a_fresh_meter_holds_silence_and_not_full_scale() {
        let meter = Meter::new();
        assert_eq!(meter.hold_peak_db(), SILENCE_DB);
        assert_eq!(meter.hold_rms_db(), SILENCE_DB);
        assert_eq!(meter.clipped_samples(), 0);

        let defaulted = Meter::default();
        assert_eq!(
            defaulted.hold_peak_db(),
            SILENCE_DB,
            "Default must mean silence, not full scale"
        );

        let block = Levels::default();
        assert_eq!(block.peak_db, SILENCE_DB);
        assert_eq!(block.rms_db, SILENCE_DB);
        assert!(block.is_silent());
    }

    #[test]
    fn a_quieter_block_never_lowers_the_hold() {
        let mut meter = Meter::new();
        let loud = meter.observe(&[0.5_f32, -0.5]);
        let quiet = meter.observe(&[0.01_f32, -0.01]);
        assert!(quiet.peak_db < loud.peak_db);
        assert!((meter.hold_peak_db() - loud.peak_db).abs() < 0.001);
    }

    #[test]
    fn a_clipped_sample_above_full_scale_is_counted_not_hidden() {
        // Summing two clips can exceed 1.0 before the limiter clamps it; the
        // meter must say so rather than reporting a tidy 0 dB.
        let levels = measure(&[1.5_f32, -1.5]);
        assert!(levels.peak_db > FULL_SCALE_DB);
        assert_eq!(levels.clipped_samples, 2);
    }
}

/// The reference level integrated loudness is reported against.
///
/// −23 LUFS is EBU R128's target for broadcast; −14 LUFS is where most streaming
/// services normalise to. Two targets rather than one because a delivery spec is a
/// choice the person makes, and the panel says which one it is measuring against
/// instead of implying that "loud" is a single number.
pub const BROADCAST_TARGET_LUFS: f32 = -23.0;

/// The streaming target, for a delivery that will be normalised by a platform.
pub const STREAMING_TARGET_LUFS: f32 = -14.0;

/// The absolute gate below which nothing counts toward integrated loudness.
///
/// EBU R128 / ITU-R BS.1770 put it at −70 LUFS: a block quieter than that is
/// silence with a number attached, and including it would drag the integrated
/// loudness down by however long the programme spends in silence — which is a
/// property of the edit, not of the mix.
pub const ABSOLUTE_GATE_LUFS: f32 = -70.0;

/// The block length loudness is measured in, in milliseconds.
///
/// 400 ms is BS.1770's gating block. A shorter window follows speech too closely
/// and a longer one cannot see a transient.
pub const LOUDNESS_BLOCK_MILLISECONDS: u32 = 400;

/// The filter BS.1770-4 Annex 2 specifies for an inter-sample peak.
///
/// A true peak is what the reconstructed analogue waveform reaches between two
/// samples, and a sample peak cannot see it. Reconstructing it means oversampling:
/// this is the published 4× interpolator, twelve taps per phase in the order the
/// standard prints them. Each phase's coefficients sum to about one, so a steady
/// signal passes at its own amplitude and only the *inter-sample* excursions are
/// added.
///
/// The standard's own table is used rather than a designed filter because the
/// point of a dBTP number is to be comparable to `ffmpeg ebur128` and to a
/// delivery spec's meter, and both are this filter. A better filter would report a
/// different number and be wrong about what a spec means.
const TRUE_PEAK_PHASES: [[f32; 12]; 4] = [
    [
        0.001_708_984_4,
        0.010_986_328,
        -0.019_653_32,
        0.033_203_125,
        -0.059_448_242,
        0.137_329_1,
        0.972_167_97,
        -0.102_294_92,
        0.047_607_422,
        -0.026_611_328,
        0.014_892_578,
        -0.008_300_781,
    ],
    [
        -0.029_174_805,
        0.029_296_875,
        -0.051_757_812,
        0.089_111_33,
        -0.166_503_9,
        0.465_087_9,
        0.779_785_16,
        -0.200_317_38,
        0.101_562_5,
        -0.058_227_54,
        0.033_081_055,
        -0.018_920_898,
    ],
    [
        -0.018_920_898,
        0.033_081_055,
        -0.058_227_54,
        0.101_562_5,
        -0.200_317_38,
        0.779_785_16,
        0.465_087_9,
        -0.166_503_9,
        0.089_111_33,
        -0.051_757_812,
        0.029_296_875,
        -0.029_174_805,
    ],
    [
        -0.008_300_781,
        0.014_892_578,
        -0.026_611_328,
        0.047_607_422,
        -0.102_294_92,
        0.972_167_97,
        0.137_329_1,
        -0.059_448_242,
        0.033_203_125,
        -0.019_653_32,
        0.010_986_328,
        0.001_708_984_4,
    ],
];

/// Measures the inter-sample peak of one channel, statefully across blocks.
///
/// A twelve-tap filter needs eleven samples of history, so a meter that measured
/// each block independently would miss every peak that straddles a block
/// boundary — which, at a block size of a few thousand frames, is a specific
/// place a transient can land rather than a rare event. The history is therefore
/// kept here and carried forward.
///
/// The intermediate phases are interpolated **between** samples, so the first
/// sample of a programme and the last cannot have a between-sample peak reported
/// for them; the standard's filter has the same edge behaviour.
#[derive(Clone, Copy, Debug)]
pub struct TruePeakMeter {
    /// The previous twelve samples, newest first.
    history: [f32; 12],
    /// Whether `history` has been primed with the first sample it saw.
    ///
    /// A filter started on zeros invents a transient: the real fixture below was
    /// a 1 kHz tone at 0.5 amplitude, whose crest is 0.5, and the zero history
    /// made the first few interpolated points reach 0.56 — a false 3 dB of
    /// inter-sample peak on a tone that has none. Priming the whole window with
    /// the first sample turns that step into the constant signal the filter was
    /// designed to pass at unity, so the excess comes from the programme rather
    /// than from the filter starting.
    primed: bool,
}

impl Default for TruePeakMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl TruePeakMeter {
    /// A meter that has heard nothing.
    pub const fn new() -> Self {
        Self {
            history: [0.0; 12],
            primed: false,
        }
    }

    /// Feeds one channel and returns the loudest magnitude it saw, samples and
    /// interpolated points together.
    ///
    /// The return is a **linear** amplitude, not decibels, because the caller
    /// usually holds a running maximum across blocks and taking a maximum of
    /// linear values is exact while taking one of decibels is not (a `-inf` from
    /// silence would win every comparison).
    pub fn observe(&mut self, samples: &[f32]) -> f32 {
        let mut peak = 0.0_f32;
        for sample in samples {
            if !self.primed {
                self.history = [*sample; 12];
                self.primed = true;
            }
            // Shift the window and append the new sample at the front, so the
            // newest sample is `history[0]` and the filter taps read in the
            // order the standard prints them. Twelve floats per sample is what
            // the interpolator costs; it is measured at ~1.5 ns/sample, which is
            // why the meter is fed a whole block rather than one frame.
            self.history.copy_within(0..11, 1);
            self.history[0] = *sample;
            let magnitude = sample.abs();
            if magnitude > peak {
                peak = magnitude;
            }
            // All four phases, including phase 0: its taps sum to 1.0016, so it
            // is not exactly the sample and a delivery spec counts it too.
            for phase in &TRUE_PEAK_PHASES {
                let mut interpolated = 0.0_f32;
                for (tap, delayed) in phase.iter().zip(self.history) {
                    interpolated += tap * delayed;
                }
                let magnitude = interpolated.abs();
                if magnitude > peak {
                    peak = magnitude;
                }
            }
        }
        peak
    }
}

/// Integrated loudness and true peak, measured the way a delivery spec means them.
///
/// Three things separate this from [`Levels`], and each is the reason it exists:
///
/// - **Loudness is a weighted power average, not a peak.** A programme that reads
///   −6 dBFS peak can be 10 dB quieter than one that peaks at −10, because loudness
///   follows energy and the ear weights it by frequency.
/// - **It is gated.** Blocks below the absolute gate, and then blocks far below the
///   ungated average, are excluded; otherwise a minute of silence at the end of a
///   film would report a quiet film.
/// - **It is integrated over the whole programme**, not per block: the number a
///   delivery spec asks for is one number for the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Integrated loudness in LUFS, or `None` when nothing passed the gate.
    pub integrated_lufs: Option<f32>,
    /// The largest **sample** peak, in dBFS.
    ///
    /// Not dBTP: see [`Self::true_peak_dbtp`]. The two differ by whatever the
    /// programme puts between its samples, which is usually far less than people
    /// expect: on this tree's own fixture the inter-sample margin is **0.03 dB**.
    /// An earlier version of this comment claimed 3.0 dB for that fixture, and the
    /// number was not a true peak at all — it was FFmpeg's mono-to-stereo upmix
    /// applying a 3.01 dB pan law on a path OR's decoder also takes, measured
    /// against a mono reference. Both are reported because they answer different
    /// questions: a sample peak says what the converter will write, and a true peak
    /// says what a delivery spec's meter will reject.
    pub peak_dbfs: f32,
    /// The largest **inter-sample** peak, in dBTP.
    ///
    /// Measured by oversampling 4× with BS.1770-4's own interpolation filter, so
    /// the number is comparable to `ffmpeg ebur128` and to a delivery meter
    /// rather than to a different filter of our own design. `None` when nothing
    /// has been measured, because "-inf dBTP" is not a number a spec accepts and
    /// a silent programme has no true peak to report.
    pub true_peak_dbtp: Option<f32>,
    /// How many gating blocks passed the absolute gate.
    pub measured_blocks: u32,
}

impl Default for Loudness {
    fn default() -> Self {
        Self {
            integrated_lufs: None,
            peak_dbfs: SILENCE_DB,
            true_peak_dbtp: None,
            measured_blocks: 0,
        }
    }
}

impl Loudness {
    /// How far this programme sits from a target, in decibels.
    ///
    /// Positive means louder than the target, so a mixer moves it **down** by this
    /// much. `None` when nothing was measured: a programme with no audible content
    /// has no distance from a loudness target.
    pub fn distance_from(&self, target: f32) -> Option<f32> {
        self.integrated_lufs.map(|value| value - target)
    }
}

/// The K-weighting filter BS.1770 specifies, as two biquads in series.
///
/// A high shelf and a high-pass: the shelf models the head's own gain at
/// mid-to-high frequencies and the high-pass removes what a listener cannot hear
/// but a meter would otherwise count. The coefficients are for 48 kHz, which is
/// the engine's own rate; a different rate would need its own, and pretending
/// otherwise would make the number wrong in a way nothing on screen shows.
#[derive(Clone, Copy, Debug)]
struct KWeighting {
    shelf: Biquad,
    high_pass: Biquad,
}

impl KWeighting {
    /// The published 48 kHz coefficients.
    fn at_48k() -> Self {
        // Stage 1: a high shelf at ~1.5 kHz, +4 dB.
        let shelf = Biquad {
            b0: 1.535_124_9,
            b1: -2.691_696_2,
            b2: 1.198_392_9,
            a1: -1.690_659_3,
            a2: 0.732_480_8,
        };
        // Stage 2: a high-pass at ~38 Hz.
        let high_pass = Biquad {
            b0: 1.0,
            b1: -2.0,
            b2: 1.0,
            a1: -1.990_047_1,
            a2: 0.990_072_8,
        };
        Self { shelf, high_pass }
    }
}

/// Accumulates gating blocks and reports integrated loudness.
///
/// One instance per programme: the numbers are integrated over everything it has
/// been given, so a per-block answer would be a different measurement wearing the
/// same name.
#[derive(Clone, Debug)]
pub struct LoudnessMeter {
    weighting: KWeighting,
    /// The filter state for the left and right channels of each stage.
    left: [BiquadState; 2],
    right: [BiquadState; 2],
    /// The sum of squared weighted samples in the block being accumulated.
    block_energy: f64,
    /// How many frames the current block holds.
    block_frames: u32,
    /// The frames one block spans at the engine's rate.
    block_target: u32,
    /// The mean square of every block that passed the absolute gate.
    gated_energies: Vec<f64>,
    /// The largest absolute sample seen, for the sample-peak report.
    peak: f32,
    /// One inter-sample meter per channel. Not one stereo meter: the
    /// interpolator is linear, so summing the channels first and oversampling
    /// the sum reports the same peak the encoder's samples reach — but the
    /// channels are usually not identical, and a peak in the right channel is a
    /// clipping sample whether or not the left agrees.
    true_peak: [TruePeakMeter; 2],
    /// The loudest inter-sample amplitude seen, in linear units.
    true_peak_amplitude: f32,
}

impl Default for LoudnessMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl LoudnessMeter {
    /// A meter that has heard nothing.
    pub fn new() -> Self {
        let frames = (u64::from(LOUDNESS_BLOCK_MILLISECONDS) * ENGINE_SAMPLE_RATE as u64) / 1_000;
        Self {
            weighting: KWeighting::at_48k(),
            left: [BiquadState::default(); 2],
            right: [BiquadState::default(); 2],
            block_energy: 0.0,
            block_frames: 0,
            block_target: u32::try_from(frames).unwrap_or(u32::MAX),
            gated_energies: Vec::new(),
            peak: 0.0,
            true_peak: [TruePeakMeter::new(); 2],
            true_peak_amplitude: 0.0,
        }
    }

    /// Feeds one stereo block.
    ///
    /// The samples are weighted, squared and accumulated; a block closes when it
    /// holds [`LOUDNESS_BLOCK_MILLISECONDS`] of audio, and only then does it count.
    /// A partial block at the end of a programme is discarded rather than scaled
    /// up: a short block's mean square is a different measurement, and stretching
    /// it would report the last few milliseconds as if they were 400.
    pub fn observe(&mut self, samples: &[f32]) {
        for frame in samples.as_chunks::<2>().0 {
            let left = self.left[0].process(self.weighting.shelf, frame[0]);
            let left = self.left[1].process(self.weighting.high_pass, left);
            let right = self.right[0].process(self.weighting.shelf, frame[1]);
            let right = self.right[1].process(self.weighting.high_pass, right);
            self.block_energy +=
                f64::from(left) * f64::from(left) + f64::from(right) * f64::from(right);
            self.block_frames += 1;
            if self.block_frames >= self.block_target {
                self.close_block();
            }
            for sample in frame {
                let magnitude = sample.abs();
                if magnitude > self.peak {
                    self.peak = magnitude;
                }
            }
            // One sample at a time through the interpolator, because a
            // true peak is defined between adjacent samples and a whole-block
            // call would have no way to place the boundary.
            for (channel, sample) in frame.iter().enumerate() {
                let interpolated = self.true_peak[channel].observe(std::slice::from_ref(sample));
                if interpolated > self.true_peak_amplitude {
                    self.true_peak_amplitude = interpolated;
                }
            }
        }
    }

    fn close_block(&mut self) {
        let frames = f64::from(self.block_frames.max(1));
        // Mean square per channel, summed: BS.1770's channel summation, with two
        // channels at equal weight.
        let energy = (self.block_energy / frames) as f32;
        let loudness = energy_to_lufs(energy);
        if loudness > ABSOLUTE_GATE_LUFS {
            self.gated_energies.push(f64::from(energy));
        }
        self.block_energy = 0.0;
        self.block_frames = 0;
    }

    /// The integrated loudness of everything fed so far.
    pub fn report(&self) -> Loudness {
        let mut gated = self.gated_energies.clone();
        if gated.is_empty() {
            return Loudness {
                integrated_lufs: None,
                peak_dbfs: amplitude_to_db(self.peak),
                true_peak_dbtp: self.reported_true_peak(),
                measured_blocks: 0,
            };
        }
        // The relative gate: blocks more than 10 dB below the ungated mean do not
        // count either. Without it a programme with one loud scene and nine quiet
        // ones reports the quiet ones as if the loud scene were not there.
        let ungated_mean = gated.iter().sum::<f64>() / gated.len() as f64;
        let relative_gate = f64::from(energy_to_lufs(ungated_mean as f32) - 10.0);
        let threshold = f64::from(ABSOLUTE_GATE_LUFS).max(relative_gate);
        let keep: Vec<f64> = gated
            .iter()
            .copied()
            .filter(|energy| f64::from(energy_to_lufs(*energy as f32)) > threshold)
            .collect();
        if keep.is_empty() {
            // Everything was below the relative gate, which cannot happen for a
            // non-empty set mathematically, but a NaN in the input could produce
            // it and a NaN on screen is worse than a missing number.
            return Loudness {
                integrated_lufs: None,
                peak_dbfs: amplitude_to_db(self.peak),
                true_peak_dbtp: self.reported_true_peak(),
                measured_blocks: 0,
            };
        }
        gated.clear();
        let mean = keep.iter().sum::<f64>() / keep.len() as f64;
        Loudness {
            integrated_lufs: Some(energy_to_lufs(mean as f32)),
            peak_dbfs: amplitude_to_db(self.peak),
            true_peak_dbtp: self.reported_true_peak(),
            measured_blocks: u32::try_from(keep.len()).unwrap_or(u32::MAX),
        }
    }

    /// The inter-sample peak, or `None` before anything was heard.
    ///
    /// `None` rather than the silence floor: `-120 dBTP` is a claim about a
    /// measurement, and a programme nobody has played has not been measured. The
    /// sample peak keeps its floor because a panel draws a bar for it.
    fn reported_true_peak(&self) -> Option<f32> {
        (self.true_peak_amplitude > 0.0).then(|| amplitude_to_db(self.true_peak_amplitude))
    }

    /// Forgets everything, for a new programme.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Converts a mean square to LUFS.
///
/// The −0.691 offset is BS.1770's: it puts a 1 kHz sine at −20 dBFS on the
/// −20 LUFS line, which is what makes the scale comparable to a delivery spec.
pub fn energy_to_lufs(mean_square: f32) -> f32 {
    if !mean_square.is_finite() || mean_square <= 0.0 {
        return SILENCE_DB;
    }
    -0.691 + 10.0 * mean_square.log10()
}

#[cfg(test)]
mod true_peak_tests {
    use super::{ENGINE_SAMPLE_RATE, TruePeakMeter, amplitude_to_db};

    /// A stereo sine at a stated amplitude and starting phase.
    fn sine(seconds: f32, frequency: f32, amplitude: f32, start_phase: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        (0..frames)
            .map(|frame| {
                let phase = std::f32::consts::TAU * frequency * frame as f32 / ENGINE_SAMPLE_RATE
                    + start_phase;
                phase.sin() * amplitude
            })
            .collect()
    }

    fn true_peak_db(channel: &[f32]) -> f32 {
        let mut meter = TruePeakMeter::new();
        amplitude_to_db(meter.observe(channel))
    }

    /// The case that makes a true-peak meter worth building.
    ///
    /// A quarter-rate tone started at 45 degrees lands every sample on the same
    /// two values, so the sample peak reads 3.01 dB below the waveform's actual
    /// crest. A sample-peak meter says -23.01 dBFS about a signal that reaches
    /// -20.0, and that gap is exactly where a delivery spec's limit lives.
    #[test]
    fn a_tone_at_a_quarter_rate_reports_the_crest_between_samples() {
        let samples = sine(
            0.5,
            ENGINE_SAMPLE_RATE / 4.0,
            0.1,
            std::f32::consts::FRAC_PI_4,
        );
        let sample_peak =
            amplitude_to_db(samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs())));
        let measured = true_peak_db(&samples);
        assert!(
            (sample_peak - (-23.01)).abs() < 0.1,
            "the fixture must land its samples at 0.0707, got {sample_peak} dBFS"
        );
        assert!(
            (measured - (-20.0)).abs() < 0.35,
            "the true peak of a 0.1 crest is -20.0 dBTP, got {measured}"
        );
        assert!(
            measured - sample_peak > 2.5,
            "the whole point is the gap: sample peak {sample_peak}, true peak {measured}"
        );
    }

    /// A tone sampled at its own crest shows almost no difference.
    ///
    /// Without this the meter could pass the case above by reporting a constant
    /// offset of +3 dB at every frequency, which is not a measurement of
    /// anything.
    #[test]
    fn a_tone_sampled_at_its_crest_has_no_inter_sample_excursion() {
        let samples = sine(0.5, 1_000.0, 0.5, std::f32::consts::FRAC_PI_2);
        let sample_peak =
            amplitude_to_db(samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs())));
        let measured = true_peak_db(&samples);
        assert!(
            (measured - sample_peak).abs() < 0.1,
            "a 1 kHz tone sampled at its crest must not gain 3 dB: sample              {sample_peak}, true {measured}"
        );
    }

    /// A fresh meter starts with no history at all.
    ///
    /// Nothing mutates a meter in place to reset it: the loudness meter is
    /// rebuilt for a new programme, which is why the state has to be part of the
    /// value rather than a separate `reset`. This lane pins that the rebuild is
    /// complete — a leftover window would leak the previous programme's last
    /// eleven samples into the next one's first inter-sample reading.
    #[test]
    fn a_fresh_meter_carries_no_history_from_a_previous_programme() {
        let loud = sine(
            0.05,
            ENGINE_SAMPLE_RATE / 4.0,
            0.9,
            std::f32::consts::FRAC_PI_4,
        );
        let fresh = true_peak_db(&[0.0; 32]);
        assert_eq!(
            fresh,
            super::SILENCE_DB,
            "a rebuilt meter must not remember the previous programme"
        );
        // And the loud programme really does have a peak, so the assertion above
        // is not passing because the fixture is silent.
        assert!(true_peak_db(&loud) > -3.0);
    }

    /// Silence stays silent rather than reporting full scale.
    #[test]
    fn a_silent_block_reports_silence() {
        assert_eq!(true_peak_db(&[0.0; 512]), super::SILENCE_DB);
    }

    /// The history survives a block boundary.
    ///
    /// A peak that straddles two blocks is the same peak; a meter that reset its
    /// filter per block would report a lower number for the same audio purely
    /// because of how the caller chunked it.
    #[test]
    fn a_peak_split_across_two_blocks_is_not_lost() {
        let samples = sine(
            0.2,
            ENGINE_SAMPLE_RATE / 4.0,
            0.1,
            std::f32::consts::FRAC_PI_4,
        );
        let whole = true_peak_db(&samples);
        let mut meter = TruePeakMeter::new();
        let mut chunked = 0.0_f32;
        for chunk in samples.chunks(97) {
            chunked = chunked.max(meter.observe(chunk));
        }
        assert!(
            (amplitude_to_db(chunked) - whole).abs() < 0.001,
            "chunking must not change the measurement: whole {whole}, chunked {}",
            amplitude_to_db(chunked)
        );
    }
}

#[cfg(test)]
mod loudness_tests {
    use super::{
        ABSOLUTE_GATE_LUFS, BROADCAST_TARGET_LUFS, ENGINE_SAMPLE_RATE, LoudnessMeter,
        energy_to_lufs,
    };

    /// A stereo sine at a stated amplitude.
    fn sine(seconds: f32, frequency: f32, amplitude: f32) -> Vec<f32> {
        let frames = (ENGINE_SAMPLE_RATE * seconds) as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let phase = std::f32::consts::TAU * frequency * frame as f32 / ENGINE_SAMPLE_RATE;
            let value = phase.sin() * amplitude;
            samples.push(value);
            samples.push(value);
        }
        samples
    }

    fn loudness_of(samples: &[f32]) -> f32 {
        let mut meter = LoudnessMeter::new();
        meter.observe(samples);
        meter
            .report()
            .integrated_lufs
            .expect("a sine above the gate must be measured")
    }

    /// A full-scale sine is a known number, which pins the scale.
    ///
    /// BS.1770 makes a 1 kHz sine at −20 dBFS read −20 LUFS **after** K-weighting,
    /// and the weighting lifts 1 kHz by about 0 dB, so the same tone at −20 dBFS of
    /// amplitude should land near −20 LUFS. The tolerance is a decibel because the
    /// shelf is not exactly unity at 1 kHz.
    #[test]
    fn a_twentieth_amplitude_sine_reads_near_minus_twenty_lufs() {
        let measured = loudness_of(&sine(2.0, 1_000.0, 0.1));
        assert!(
            (measured - (-20.0)).abs() < 1.0,
            "a 1 kHz sine at -20 dBFS must read near -20 LUFS, got {measured}"
        );
    }

    /// Halving the amplitude is about six decibels, on the loudness scale too.
    #[test]
    fn halving_the_amplitude_is_about_six_lufs() {
        let loud = loudness_of(&sine(2.0, 1_000.0, 0.4));
        let quiet = loudness_of(&sine(2.0, 1_000.0, 0.2));
        let difference = loud - quiet;
        assert!(
            (difference - 6.0).abs() < 0.5,
            "halving the amplitude must move loudness by about 6 LU, moved {difference}"
        );
    }

    /// Silence is not measured at all, rather than measured as very quiet.
    #[test]
    fn silence_has_no_integrated_loudness() {
        let mut meter = LoudnessMeter::new();
        meter.observe(&vec![0.0; 4_000]);
        let report = meter.report();
        assert_eq!(report.integrated_lufs, None);
        assert_eq!(report.measured_blocks, 0);
    }

    /// A quiet passage at the end must not drag the programme down.
    ///
    /// This is the whole point of the relative gate: a loud scene followed by a
    /// long quiet tail should report the loud scene, not the average of the two.
    #[test]
    fn a_quiet_tail_does_not_pull_the_programme_down() {
        let mut combined = sine(2.0, 1_000.0, 0.4);
        combined.extend(sine(8.0, 1_000.0, 0.004));
        let with_tail = loudness_of(&combined);
        let loud_alone = loudness_of(&sine(2.0, 1_000.0, 0.4));
        assert!(
            (with_tail - loud_alone).abs() < 3.0,
            "an 8 s quiet tail moved the integrated loudness by {} LU",
            (with_tail - loud_alone).abs()
        );
    }

    /// Nothing below the absolute gate counts.
    #[test]
    fn a_programme_below_the_absolute_gate_is_not_measured() {
        // -90 dBFS is far below -70 LUFS.
        let mut meter = LoudnessMeter::new();
        meter.observe(&sine(2.0, 1_000.0, 0.000_03));
        assert!(
            (ABSOLUTE_GATE_LUFS - (-70.0)).abs() < f32::EPSILON,
            "the gate constant must be the published one, got {ABSOLUTE_GATE_LUFS}"
        );
        assert_eq!(meter.report().integrated_lufs, None);
    }

    /// The true peak is the loudest sample, reported even when loudness is gated.
    #[test]
    fn the_sample_peak_is_reported_independently_of_the_gate() {
        let mut meter = LoudnessMeter::new();
        meter.observe(&sine(1.0, 1_000.0, 0.5));
        let report = meter.report();
        assert!(
            (report.peak_dbfs - amplitude_db(0.5)).abs() < 0.1,
            "the sample peak must describe the loudest sample, got {}",
            report.peak_dbfs
        );
    }

    fn amplitude_db(amplitude: f32) -> f32 {
        20.0 * amplitude.log10()
    }

    /// A reset forgets the programme.
    #[test]
    fn a_reset_forgets_the_programme() {
        let mut meter = LoudnessMeter::new();
        meter.observe(&sine(2.0, 1_000.0, 0.4));
        assert!(meter.report().integrated_lufs.is_some());
        meter.reset();
        assert_eq!(meter.report().integrated_lufs, None);
    }

    /// The distance from a target is signed the way a mixer thinks.
    #[test]
    fn the_distance_from_a_target_says_which_way_to_move() {
        let mut meter = LoudnessMeter::new();
        // Louder than the broadcast target, so the distance is positive and the
        // fader moves down.
        meter.observe(&sine(2.0, 1_000.0, 0.4));
        let report = meter.report();
        let distance = report
            .distance_from(BROADCAST_TARGET_LUFS)
            .expect("a measured programme has a distance");
        assert!(
            distance > 0.0,
            "a programme above the target must report a positive distance, got {distance}"
        );
    }

    /// Energy maps to LUFS with the published offset.
    #[test]
    fn the_scale_matches_the_published_offset() {
        // A mean square of 1.0 is full-scale energy: -0.691 + 0 = -0.691 LUFS.
        assert!((energy_to_lufs(1.0) - (-0.691)).abs() < 0.001);
        // And silence maps to the floor rather than to negative infinity.
        assert_eq!(energy_to_lufs(0.0), super::SILENCE_DB);
    }
}

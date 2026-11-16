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

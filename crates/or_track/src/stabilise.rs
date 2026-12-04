//! Undoing a camera's shake rather than following a subject.
//!
//! A track and a stabiliser are the same measurement used to opposite ends. A
//! track moves a layer to where a thing went; a stabiliser moves the frame back
//! to where the camera meant to be. Both start from per-frame shifts, and the
//! difference is entirely in which curve is subtracted.
//!
//! # The path, and why it is smoothed before it is subtracted
//!
//! Shifts accumulate into a path: frame by frame, where the camera had drifted
//! to. Subtracting that path outright would hold the picture perfectly still and
//! crop away everything the camera ever panned across — a stabiliser that
//! answers a pan by refusing to pan. So the path is smoothed first, and the
//! correction is `path - smoothed_path`: the shake (fast) is removed and the
//! intent (slow) is kept.
//!
//! The smoothing here is a centred moving average over a window of frames. It is
//! the simplest smoother that keeps a pan, and its cost is a fixed lag of half a
//! window at each end, which is why the ends are padded by repeating the first
//! and last sample instead of shrinking the window: a shorter window at the ends
//! would smooth less exactly where the operator is most likely to be moving.

use crate::{Measurement, Translation};
use or_core::RationalTime;
use std::fmt;

/// How to turn measurements into a correction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StabiliseOptions {
    /// Frames either side of a sample that the smoothing average includes.
    ///
    /// Larger keeps more of a deliberate pan and removes less shake; `0` is not
    /// a stabiliser at all, it subtracts the whole path, and is refused.
    pub window_frames: u32,
    /// The most the frame may be moved to correct it, in source pixels.
    ///
    /// A correction is a crop: moving the picture by `n` pixels throws away `n`
    /// pixels of the frame's own edge. Past this limit the correction is clamped
    /// and the remainder is reported in [`StabilisedPath::residual_pixels`],
    /// because silently cropping half the frame to hold a shot still is a worse
    /// answer than admitting the shot moved too far to save.
    pub max_correction_pixels: f32,
}

impl Default for StabiliseOptions {
    fn default() -> Self {
        Self {
            window_frames: 12,
            max_correction_pixels: 32.0,
        }
    }
}

impl StabiliseOptions {
    /// Returns `self` with a window of at least one frame and a finite,
    /// non-negative correction limit.
    pub fn clamped(self) -> Self {
        Self {
            window_frames: self.window_frames.max(1),
            max_correction_pixels: if self.max_correction_pixels.is_finite() {
                self.max_correction_pixels.max(0.0)
            } else {
                0.0
            },
        }
    }
}

/// Why a stabilisation could not be produced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StabiliseError {
    /// Fewer than two measurements: a path needs a step.
    TooFewSamples,
}

impl fmt::Display for StabiliseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TooFewSamples => "a stabilised path needs at least two samples",
        })
    }
}

impl std::error::Error for StabiliseError {}

/// A correction per frame, and how much of the shake it could not remove.
#[derive(Clone, Debug, PartialEq)]
pub struct StabilisedPath {
    /// One entry per input measurement, in the same order.
    pub corrections: Vec<Correction>,
    /// The largest distance the clamp threw away, in source pixels.
    ///
    /// Zero when every correction fit inside the limit. A caller that reports
    /// "stabilised" while this is large is describing a crop, not a fix.
    pub residual_pixels: f32,
}

/// What one frame needs, in source pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    /// Where the measurement was taken.
    pub at: RationalTime,
    /// How far to move this frame, positive to the right, in source pixels.
    pub dx_pixels: f32,
    /// How far to move this frame, positive downwards, in source pixels.
    pub dy_pixels: f32,
    /// What the clamp removed from the wanted correction, in source pixels.
    pub residual_pixels: f32,
}

/// Turns per-frame measurements into per-frame corrections.
///
/// The returned corrections are in source pixels and in the picture's own
/// direction, like [`Measurement`] itself: a correction of `+2` moves the frame
/// two pixels to the right. Converting to canvas units is
/// [`crate::translation_track`]'s arithmetic, applied to the corrections rather
/// than to the measurements.
pub fn stabilise(
    measurements: &[Measurement],
    options: StabiliseOptions,
) -> Result<StabilisedPath, StabiliseError> {
    if measurements.len() < 2 {
        return Err(StabiliseError::TooFewSamples);
    }
    let options = options.clamped();
    let path = absolute_path(measurements);
    let smoothed = smoothest_path(&path, options.window_frames);
    let mut corrections = Vec::with_capacity(measurements.len());
    let mut residual_pixels: f32 = 0.0;
    for (index, measurement) in measurements.iter().enumerate() {
        // Smoothed MINUS walked: the shift that puts the picture back on the
        // path the camera intended. `path - smoothed` would push it further in
        // the direction it had already drifted, which is the opposite of what a
        // stabiliser is for.
        let wanted_dx = smoothed[index].0 - path[index].0;
        let wanted_dy = smoothed[index].1 - path[index].1;
        let wanted = (wanted_dx * wanted_dx + wanted_dy * wanted_dy).sqrt();
        let (dx, dy) = if wanted > options.max_correction_pixels {
            let scale = options.max_correction_pixels / wanted;
            (wanted_dx * scale, wanted_dy * scale)
        } else {
            (wanted_dx, wanted_dy)
        };
        let residual = (wanted_dx - dx).hypot(wanted_dy - dy);
        residual_pixels = residual_pixels.max(residual);
        corrections.push(Correction {
            at: measurement.at,
            dx_pixels: dx,
            dy_pixels: dy,
            residual_pixels: residual,
        });
    }
    Ok(StabilisedPath {
        corrections,
        residual_pixels,
    })
}

/// The cumulative path a camera took, from the shifts between frames.
fn absolute_path(measurements: &[Measurement]) -> Vec<(f32, f32)> {
    measurements
        .iter()
        .map(|measurement| (measurement.dx_pixels, measurement.dy_pixels))
        .collect()
}

/// The centred moving average of `path`, padded at both ends.
pub fn smoothest_path(path: &[(f32, f32)], window_frames: u32) -> Vec<(f32, f32)> {
    if path.is_empty() {
        return Vec::new();
    }
    let half = (window_frames.max(1) as usize) / 2;
    let last = path.len() - 1;
    // The window always holds `2 * half + 1` samples, taken with the index
    // clamped to the path. A shrinking window at the ends would smooth less
    // exactly where the operator is most likely to be mid-move, and the
    // correction there would then jump by whatever the shorter average missed.
    let count = (half * 2 + 1) as f32;
    let mut smoothed = Vec::with_capacity(path.len());
    for index in 0..path.len() {
        let mut x = 0.0f32;
        let mut y = 0.0f32;
        for offset in 0..=(half * 2) {
            // `index + offset` can dip below zero only through the saturating
            // subtraction below, so the clamp is written as a min then a max on
            // the signed value rather than as unsigned arithmetic.
            let signed = index as isize + offset as isize - half as isize;
            let sample = path[signed.clamp(0, last as isize) as usize];
            x += sample.0;
            y += sample.1;
        }
        smoothed.push((x / count, y / count));
    }
    smoothed
}

/// Applies a stabilised path to the measurements, so the result can be written
/// as ordinary keyframes.
///
/// A measurement says how far the picture moved; a correction says how far to
/// move it back. Both are in the picture's own direction, so the corrections can
/// be fed to [`crate::translation_track`] unchanged and a stabilised clip is
/// stored exactly like a tracked one.
pub fn corrected_measurements(
    measurements: &[Measurement],
    path: &StabilisedPath,
) -> Vec<Measurement> {
    measurements
        .iter()
        .zip(&path.corrections)
        .map(|(measurement, correction)| Measurement {
            at: measurement.at,
            dx_pixels: correction.dx_pixels,
            dy_pixels: correction.dy_pixels,
            confidence: measurement.confidence,
        })
        .collect()
}

/// Turns a single measurement into a translation, for callers that hold one.
pub fn as_translation(measurement: Measurement) -> Translation {
    Translation {
        dx_pixels: measurement.dx_pixels,
        dy_pixels: measurement.dy_pixels,
        confidence: measurement.confidence,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        StabiliseError, StabiliseOptions, corrected_measurements, smoothest_path, stabilise,
    };
    use crate::Measurement;
    use or_core::RationalTime;

    fn at(index: i64) -> RationalTime {
        RationalTime::new(index, 30).unwrap()
    }

    fn measurements(shifts: &[(f32, f32)]) -> Vec<Measurement> {
        shifts
            .iter()
            .enumerate()
            .map(|(index, (dx, dy))| Measurement {
                at: at(index as i64),
                dx_pixels: *dx,
                dy_pixels: *dy,
                confidence: 1.0,
            })
            .collect()
    }

    #[test]
    fn a_still_shot_needs_no_correction() {
        let still = measurements(&[(0.0, 0.0); 8]);
        let path = stabilise(&still, StabiliseOptions::default()).expect("eight samples");
        for correction in &path.corrections {
            assert_eq!(correction.dx_pixels, 0.0);
            assert_eq!(correction.dy_pixels, 0.0);
        }
        assert_eq!(path.residual_pixels, 0.0);
    }

    #[test]
    fn a_shake_is_pushed_back_towards_the_average() {
        // A camera that jumps right, then settles: the smoothing sees a slowly
        // rising average and the correction pushes the frames back towards it.
        let shaking = measurements(&[
            (0.0, 0.0),
            (6.0, 0.0),
            (0.0, 0.0),
            (6.0, 0.0),
            (0.0, 0.0),
            (6.0, 0.0),
        ]);
        let path = stabilise(&shaking, StabiliseOptions::default()).expect("six samples");
        let moved: f32 = path
            .corrections
            .iter()
            .map(|correction| correction.dx_pixels.abs())
            .sum();
        assert!(moved > 0.0, "a shaking shot must be corrected somewhere");
        // The correction opposes the shake: on a frame that jumped right, the
        // correction is negative.
        let jolted = path.corrections[1].dx_pixels;
        assert!(
            jolted < 0.0,
            "a frame that moved right should be moved back left, got {jolted}"
        );
    }

    #[test]
    fn a_steady_pan_is_not_fought() {
        // Two pixels a frame for twenty frames is a pan, not a shake. A
        // stabiliser that answered it would refuse to pan: away from the ends,
        // where the smoothing window is fully inside the path, the correction
        // must be nil.
        let panning: Vec<(f32, f32)> = (0..20).map(|_| (2.0, 0.0)).collect();
        let path = stabilise(&measurements(&panning), StabiliseOptions::default())
            .expect("twenty samples");
        let half = (StabiliseOptions::default().window_frames / 2) as usize;
        for correction in &path.corrections[half..path.corrections.len() - half] {
            assert!(
                correction.dx_pixels.abs() < 0.01,
                "a steady pan is not a shake, got {}",
                correction.dx_pixels
            );
        }
        // At the ends the window has to lean on the nearest samples, so a
        // correction remains; it must stay a fraction of the pan it is looking
        // at rather than inverting it.
        for correction in &path.corrections {
            assert!(
                correction.dx_pixels.abs() < 2.0 * half as f32,
                "the end correction must stay bounded, got {}",
                correction.dx_pixels
            );
        }
    }

    #[test]
    fn a_correction_past_the_limit_is_clamped_and_the_remainder_reported() {
        let options = StabiliseOptions {
            window_frames: 2,
            max_correction_pixels: 1.0,
        };
        let shaking = measurements(&[(0.0, 0.0), (40.0, 0.0), (0.0, 0.0), (0.0, 0.0)]);
        let path = stabilise(&shaking, options).expect("four samples");
        for correction in &path.corrections {
            let moved = correction.dx_pixels.hypot(correction.dy_pixels);
            assert!(moved <= 1.0 + 1e-3, "the limit must hold, got {moved}");
        }
        assert!(
            path.residual_pixels > 0.0,
            "a clamp that removed something must say so"
        );
    }

    #[test]
    fn one_measurement_is_not_a_path() {
        assert_eq!(
            stabilise(&measurements(&[(1.0, 1.0)]), StabiliseOptions::default()),
            Err(StabiliseError::TooFewSamples)
        );
        assert_eq!(
            stabilise(&[], StabiliseOptions::default()),
            Err(StabiliseError::TooFewSamples)
        );
    }

    #[test]
    fn the_smoothing_average_is_centred_and_padded_rather_than_shortened() {
        let path = vec![(0.0, 0.0), (0.0, 0.0), (9.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let smoothed = smoothest_path(&path, 2);
        assert_eq!(smoothed.len(), path.len());
        // A window of two frames is one either side, so the first sample's
        // window reaches before the path and repeats the first entry: three
        // samples of zero, and no part of the spike. The sample after it takes
        // in the spike, and the average is over three samples, not two — the
        // window never shrinks.
        assert_eq!(smoothed[0], (0.0, 0.0));
        assert_eq!(smoothed[1].0, 3.0, "9 spread over a three-sample window");
        assert_eq!(smoothed[2].0, 3.0);
        assert_eq!(
            smoothed[4],
            (0.0, 0.0),
            "the far end repeats the last entry the same way"
        );
        assert!(
            smoothed[2].0 > 0.0 && smoothed[2].0 < 9.0,
            "the spike is spread, got {}",
            smoothed[2].0
        );
    }

    #[test]
    fn corrections_can_be_written_as_ordinary_measurements() {
        let shaking = measurements(&[(0.0, 0.0), (4.0, 2.0), (0.0, 0.0)]);
        let path = stabilise(&shaking, StabiliseOptions::default()).expect("three samples");
        let corrected = corrected_measurements(&shaking, &path);
        assert_eq!(corrected.len(), shaking.len());
        for (source, written) in shaking.iter().zip(&corrected) {
            assert_eq!(source.at, written.at);
            assert_eq!(source.confidence, written.confidence);
        }
        assert_ne!(corrected[1].dx_pixels, shaking[1].dx_pixels);
    }
}

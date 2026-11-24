//! Finding the shift between a patch and the frame after it.

use crate::luma::{LumaPlane, Patch};
use crate::{
    DEFAULT_SEARCH_RADIUS_PIXELS, MAX_PATCH_SIDE, MAX_SEARCH_RADIUS_PIXELS, MIN_PATCH_SIDE,
    Measurement, Translation,
};
use or_core::{Crop, Keyframe, KeyframeEasing, KeyframeTrack, RationalTime, Transform};
use std::fmt;

/// How far and how finely to look.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SearchOptions {
    /// The furthest the patch may be found from where it was, in source pixels.
    ///
    /// Source pixels, not working pixels: a caller says how far a thing can
    /// move in the footage, and [`crate::analyse_translation`] converts that to
    /// the downscaled plane it searches on. Left in working pixels the same
    /// number would mean three times less reach on a 1080p clip than on a
    /// 360p one, for no reason the caller could see.
    pub radius_pixels: u32,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            radius_pixels: DEFAULT_SEARCH_RADIUS_PIXELS,
        }
    }
}

impl SearchOptions {
    /// Returns `self` with its radius brought inside
    /// `1..=MAX_SEARCH_RADIUS_PIXELS`.
    ///
    /// Clamped rather than refused, because a radius is a tuning knob a caller
    /// passes through and not a value that could corrupt a project: the worst a
    /// too-large radius can do is cost time, and the ceiling is what bounds it.
    pub const fn clamped(self) -> Self {
        let radius = if self.radius_pixels == 0 {
            1
        } else if self.radius_pixels > MAX_SEARCH_RADIUS_PIXELS {
            MAX_SEARCH_RADIUS_PIXELS
        } else {
            self.radius_pixels
        };
        Self {
            radius_pixels: radius,
        }
    }
}

/// Why an estimate could not be made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EstimateError {
    /// The patch is smaller than [`MIN_PATCH_SIDE`] on one side.
    PatchTooSmall,
    /// The patch does not fit in the frame it was asked to be taken from.
    PatchOutsideFrame,
    /// No shift inside the search radius kept the patch inside the frame.
    NoOverlap,
    /// Two frames of different sizes cannot have a rigid shift between them.
    FrameSizeChanged,
}

impl fmt::Display for EstimateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::PatchTooSmall => "the tracked patch is too small to measure",
            Self::PatchOutsideFrame => "the tracked patch does not fit in the frame",
            Self::NoOverlap => "the search radius leaves no part of the patch inside the frame",
            Self::FrameSizeChanged => "the two frames are not the same size",
        })
    }
}

impl std::error::Error for EstimateError {}

/// Finds where `patch` went in `frame`, given that it started at `(origin_x,
/// origin_y)` in the reference frame.
///
/// The search is exhaustive over whole pixels inside `options.radius_pixels`,
/// which is why the radius has a ceiling: a coarse-to-fine pyramid finds a
/// large shift faster but reports a minimum it never visited, and a wrong
/// answer that looks as confident as a right one is worse than a slow one.
pub fn estimate_translation(
    frame: LumaPlane<'_>,
    patch: &Patch,
    origin_x: u32,
    origin_y: u32,
    options: SearchOptions,
) -> Result<Translation, EstimateError> {
    if patch.width < MIN_PATCH_SIDE || patch.height < MIN_PATCH_SIDE {
        return Err(EstimateError::PatchTooSmall);
    }
    let options = options.clamped();
    let radius = options.radius_pixels as i32;
    let centre_x = origin_x as i32;
    let centre_y = origin_y as i32;

    let mut best = f32::MAX;
    let mut second = f32::MAX;
    let mut best_dx = 0;
    let mut best_dy = 0;
    let mut compared = 0usize;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            // A candidate only matters if it could still beat the runner-up, so
            // the acceptance test is the running second-best and the sum is
            // abandoned the moment it passes. `second` starts at infinity, so
            // the first two candidates are always compared in full and from
            // then on almost every offset is rejected after a row or two. This
            // is an exact bound, not a sampled search: the answer is the same
            // one the exhaustive loop gives.
            let Some((total, count)) =
                frame.abandoned_difference(patch, centre_x + dx, centre_y + dy, second)
            else {
                continue;
            };
            compared += 1;
            let difference = total as f32 / count as f32;
            if difference < best {
                second = best;
                best = difference;
                best_dx = dx;
                best_dy = dy;
            } else if difference < second {
                second = difference;
            }
        }
    }
    if compared == 0 {
        return Err(EstimateError::NoOverlap);
    }
    // A patch that matches equally well everywhere has found nothing, and the
    // ratio says so: the runner-up is as good as the winner, so the confidence
    // goes to zero. A patch with one clear match leaves the runner-up far
    // behind and approaches one. Using `best` alone would call a flat grey
    // patch a perfect match.
    let confidence = if second.is_finite() && second > 0.0 {
        ((second - best) / second).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Ok(Translation {
        dx_pixels: best_dx as f32,
        dy_pixels: best_dy as f32,
        confidence,
    })
}

/// Follows one patch through `frames`, returning a measurement per frame.
///
/// The reference patch is taken once and never updated, so drift accumulates
/// rather than being hidden: a tracker that re-cut its patch every frame would
/// follow a slowly changing anything and report motion on a still shot.
pub fn track_translation<'a, I>(
    reference: LumaPlane<'_>,
    origin_x: u32,
    origin_y: u32,
    patch_width: u32,
    patch_height: u32,
    frames: I,
    options: SearchOptions,
) -> Result<Vec<Measurement>, EstimateError>
where
    I: IntoIterator<Item = (RationalTime, LumaPlane<'a>)>,
{
    if patch_width < MIN_PATCH_SIDE || patch_height < MIN_PATCH_SIDE {
        return Err(EstimateError::PatchTooSmall);
    }
    let patch = reference
        .patch(origin_x, origin_y, patch_width, patch_height)
        .ok_or(EstimateError::PatchOutsideFrame)?;
    let mut measurements = Vec::new();
    for (at, frame) in frames {
        match estimate_translation(frame, &patch, origin_x, origin_y, options) {
            Ok(translation) => measurements.push(Measurement {
                at,
                dx_pixels: translation.dx_pixels,
                dy_pixels: translation.dy_pixels,
                confidence: translation.confidence,
            }),
            // A frame where the patch could not be found is a gap, not a zero:
            // recording "no movement" would report a hand-held still for a
            // moment the tracker was blind, and the decimation below would then
            // be smoothing an invented reading.
            Err(EstimateError::NoOverlap) => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(measurements)
}

/// The picture a measurement was taken on, and how it is drawn.
///
/// A tracker measures in SOURCE pixels; a transform is stored in CANVAS
/// milli-units. The two are the same number only when the picture happens to be
/// the size of the canvas and is drawn at full size, and that coincidence is
/// exactly what a conversion written against the canvas alone assumes. So the
/// conversion takes this instead, which knows the picture's own extent, the part
/// of it that survives a crop, and how large the result is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Picture {
    /// The decoded picture's size, in source pixels.
    pub source_width: u32,
    pub source_height: u32,
    /// The fraction of the picture a crop leaves visible, in basis points.
    ///
    /// A crop does not shrink the layer on screen: the visible rectangle is what
    /// fills the canvas (`source_uv = settings.crop.xy + input.uv * crop_size`),
    /// so cropping to half the width doubles the on-screen size of every
    /// remaining source pixel.
    pub visible_width_basis_points: u16,
    pub visible_height_basis_points: u16,
    /// The layer's drawn scale, in thousandths.
    ///
    /// Half scale puts one source pixel on half as much canvas, so the same
    /// source displacement needs half the correction.
    pub scale_x_milli: u32,
    pub scale_y_milli: u32,
}

impl Picture {
    /// A picture as shot: whole frame, drawn at full size.
    pub const fn new(source_width: u32, source_height: u32) -> Self {
        Self {
            source_width,
            source_height,
            visible_width_basis_points: 10_000,
            visible_height_basis_points: 10_000,
            scale_x_milli: 1_000,
            scale_y_milli: 1_000,
        }
    }

    /// A picture as a clip draws it: its transform's scale, and what the crop
    /// leaves of it.
    ///
    /// The anchor and the position are deliberately ignored. Only how far one
    /// source pixel travels across the canvas matters to a conversion, and
    /// neither of those changes it.
    pub fn of(source_width: u32, source_height: u32, transform: Transform, crop: Crop) -> Self {
        let left = u32::from(crop.left_basis_points);
        let right = u32::from(crop.right_basis_points);
        let top = u32::from(crop.top_basis_points);
        let bottom = u32::from(crop.bottom_basis_points);
        Self {
            source_width,
            source_height,
            visible_width_basis_points: (10_000u32.saturating_sub(left + right)).min(10_000) as u16,
            visible_height_basis_points: (10_000u32.saturating_sub(top + bottom)).min(10_000)
                as u16,
            scale_x_milli: transform.scale_x_milli,
            scale_y_milli: transform.scale_y_milli,
        }
    }

    #[must_use]
    pub const fn with_scale(mut self, scale_x_milli: u32, scale_y_milli: u32) -> Self {
        self.scale_x_milli = scale_x_milli;
        self.scale_y_milli = scale_y_milli;
        self
    }

    /// The visible source width, in pixels, at the finest granularity a crop
    /// allows. Never zero, so a degenerate crop cannot divide by it.
    fn visible_width(&self) -> f64 {
        let visible =
            f64::from(self.source_width) * f64::from(self.visible_width_basis_points) / 10_000.0;
        visible.max(1.0)
    }

    fn visible_height(&self) -> f64 {
        let visible =
            f64::from(self.source_height) * f64::from(self.visible_height_basis_points) / 10_000.0;
        visible.max(1.0)
    }

    /// How many canvas milli-units one source pixel is worth horizontally.
    fn horizontal_thousandths(&self) -> f64 {
        1_000.0 * f64::from(self.scale_x_milli) / 1_000.0 / self.visible_width()
    }

    fn vertical_thousandths(&self) -> f64 {
        1_000.0 * f64::from(self.scale_y_milli) / 1_000.0 / self.visible_height()
    }
}

/// Turns per-frame measurements into the transform channel that follows them.
///
/// The vertical channel is negated here and nowhere else: `y_milli_canvas` grows
/// upwards while a picture's rows grow downwards, and hiding that inversion
/// inside the caller would be one sign flip too many.
pub fn translation_track(
    measurements: &[Measurement],
    picture: Picture,
) -> (KeyframeTrack, KeyframeTrack) {
    if picture.source_width == 0 || picture.source_height == 0 {
        return (KeyframeTrack::default(), KeyframeTrack::default());
    }
    let horizontal = picture.horizontal_thousandths();
    let vertical = picture.vertical_thousandths();
    let mut x = KeyframeTrack::default();
    let mut y = KeyframeTrack::default();
    for measurement in decimate(measurements) {
        x.keyframes.push(Keyframe {
            at: measurement.at,
            value: round_milli(f64::from(measurement.dx_pixels) * horizontal),
            easing: KeyframeEasing::Linear,
        });
        y.keyframes.push(Keyframe {
            at: measurement.at,
            value: round_milli(-f64::from(measurement.dy_pixels) * vertical),
            easing: KeyframeEasing::Linear,
        });
    }
    (x, y)
}

fn round_milli(value: f64) -> i32 {
    value.round().clamp(
        -f64::from(or_core::MAX_TRANSFORM_POSITION_MILLI_CANVAS),
        f64::from(or_core::MAX_TRANSFORM_POSITION_MILLI_CANVAS),
    ) as i32
}

/// Keeps at most [`or_core::MAX_KEYFRAMES_PER_CHANNEL`] samples, losing the
/// least.
///
/// The core refuses a channel longer than that ceiling, and one measurement per
/// frame is far past it: a six-second clip at 30 fps is 180 samples against a
/// limit of 64. Sampling uniformly would be the obvious answer and the wrong
/// one — it drops exactly the frames where the estimate was unsure, which are
/// the frames a person would want to fix by hand. Keeping the first, the last
/// and the least confident in between puts the leftovers where they are
/// visible.
pub fn decimate(measurements: &[Measurement]) -> Vec<Measurement> {
    let limit = or_core::MAX_KEYFRAMES_PER_CHANNEL;
    if measurements.len() <= limit {
        return measurements.to_vec();
    }
    let mut kept: Vec<usize> = Vec::with_capacity(limit);
    if limit == 0 {
        return Vec::new();
    }
    kept.push(0);
    if limit > 1 {
        kept.push(measurements.len() - 1);
    }
    let mut ranked: Vec<usize> = (0..measurements.len()).collect();
    // Least confident first, and for equal confidence the earlier sample, so
    // the choice does not depend on the sort's stability.
    ranked.sort_by(|left, right| {
        measurements[*left]
            .confidence
            .total_cmp(&measurements[*right].confidence)
            .then(left.cmp(right))
    });
    for index in ranked {
        if kept.len() >= limit {
            break;
        }
        if !kept.contains(&index) {
            kept.push(index);
        }
    }
    kept.sort_unstable();
    kept.into_iter().map(|index| measurements[index]).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        EstimateError, Picture, SearchOptions, decimate, estimate_translation, track_translation,
        translation_track,
    };
    use crate::Measurement;
    use crate::luma::LumaPlane;
    use or_core::{KeyframeTrack, RationalTime};

    /// A plane with a bright square at `(left, top)`, on a dark field.
    fn plane_with_square(width: u32, height: u32, left: u32, top: u32, side: u32) -> Vec<u8> {
        let mut bytes = vec![16u8; (width * height) as usize];
        for row in top..(top + side).min(height) {
            for column in left..(left + side).min(width) {
                bytes[(row * width + column) as usize] = 220;
            }
        }
        bytes
    }

    #[test]
    fn a_patch_is_found_where_it_moved_to() {
        let reference_bytes = plane_with_square(64, 64, 20, 24, 16);
        let moved_bytes = plane_with_square(64, 64, 27, 19, 16);
        let reference = LumaPlane::new(64, 64, &reference_bytes).unwrap();
        let moved = LumaPlane::new(64, 64, &moved_bytes).unwrap();
        let patch = reference.patch(20, 24, 16, 16).unwrap();
        let translation = estimate_translation(moved, &patch, 20, 24, SearchOptions::default())
            .expect("the square is inside the frame");
        assert_eq!(translation.dx_pixels, 7.0, "seven pixels to the right");
        assert_eq!(translation.dy_pixels, -5.0, "five pixels up");
        assert!(
            translation.confidence > 0.5,
            "one clear match should be confident, got {}",
            translation.confidence
        );
    }

    #[test]
    fn a_flat_patch_matches_equally_well_everywhere_and_says_so() {
        let flat = vec![128u8; 64 * 64];
        let reference = LumaPlane::new(64, 64, &flat).unwrap();
        let patch = reference.patch(20, 20, 16, 16).unwrap();
        let translation = estimate_translation(reference, &patch, 20, 20, SearchOptions::default())
            .expect("a flat frame still compares");
        assert_eq!(
            translation.confidence, 0.0,
            "a patch that matches everywhere has found nothing"
        );
    }

    #[test]
    fn a_patch_smaller_than_the_minimum_is_refused_rather_than_guessed() {
        let bytes = plane_with_square(64, 64, 20, 20, 16);
        let reference = LumaPlane::new(64, 64, &bytes).unwrap();
        let patch = reference.patch(20, 20, 4, 4).unwrap();
        assert_eq!(
            estimate_translation(reference, &patch, 20, 20, SearchOptions::default()),
            Err(EstimateError::PatchTooSmall)
        );
    }

    #[test]
    fn a_patch_at_the_edge_has_its_search_limited_to_windows_that_fit() {
        let bytes = plane_with_square(32, 32, 0, 0, 8);
        let reference = LumaPlane::new(32, 32, &bytes).unwrap();
        let patch = reference.patch(0, 0, 8, 8).unwrap();
        let translation = estimate_translation(reference, &patch, 0, 0, SearchOptions::default())
            .expect("a corner patch still has windows to compare");
        assert_eq!(translation.dx_pixels, 0.0);
        assert_eq!(translation.dy_pixels, 0.0);
    }

    #[test]
    fn the_search_radius_is_clamped_to_its_ceiling_rather_than_refused() {
        assert_eq!(
            SearchOptions { radius_pixels: 0 }.clamped().radius_pixels,
            1
        );
        assert_eq!(
            SearchOptions {
                radius_pixels: u32::MAX
            }
            .clamped()
            .radius_pixels,
            crate::MAX_SEARCH_RADIUS_PIXELS
        );
    }

    #[test]
    fn tracking_walks_every_frame_and_keeps_the_clip_time_each_was_found_at() {
        let reference_bytes = plane_with_square(64, 64, 20, 24, 16);
        let reference = LumaPlane::new(64, 64, &reference_bytes).unwrap();
        let frames: Vec<(RationalTime, Vec<u8>)> = vec![
            (
                RationalTime::new(0, 1).unwrap(),
                plane_with_square(64, 64, 22, 24, 16),
            ),
            (
                RationalTime::new(1, 30).unwrap(),
                plane_with_square(64, 64, 24, 24, 16),
            ),
            (
                RationalTime::new(2, 30).unwrap(),
                plane_with_square(64, 64, 26, 24, 16),
            ),
        ];
        let planes: Vec<(RationalTime, LumaPlane<'_>)> = frames
            .iter()
            .map(|(at, bytes)| (*at, LumaPlane::new(64, 64, bytes).unwrap()))
            .collect();
        let measurements =
            track_translation(reference, 20, 24, 16, 16, planes, SearchOptions::default())
                .expect("the patch fits");
        assert_eq!(measurements.len(), 3);
        assert_eq!(measurements[0].dx_pixels, 2.0);
        assert_eq!(measurements[1].dx_pixels, 4.0);
        assert_eq!(measurements[2].dx_pixels, 6.0);
        assert_eq!(measurements[1].at, RationalTime::new(1, 30).unwrap());
    }

    #[test]
    fn the_transform_channel_is_the_shift_in_canvas_units_with_y_flipped() {
        let measurements = vec![
            Measurement {
                at: RationalTime::new(0, 1).unwrap(),
                dx_pixels: 0.0,
                dy_pixels: 0.0,
                confidence: 1.0,
            },
            Measurement {
                at: RationalTime::new(1, 30).unwrap(),
                dx_pixels: 10.0,
                dy_pixels: 5.0,
                confidence: 1.0,
            },
        ];
        let (x, y) = translation_track(&measurements, Picture::new(1_000, 1_000));
        // A picture a thousand pixels wide makes one pixel worth one
        // milli-unit, so the conversion is the identity and any error in it
        // would be visible.
        assert_eq!(x.keyframes[1].value, 10);
        assert_eq!(
            y.keyframes[1].value, -5,
            "a picture that moved down needs a layer that moved up"
        );
        assert_eq!(x.keyframes[0].value, 0);
        assert_eq!(y.keyframes[0].value, 0);
    }

    #[test]
    fn a_channel_longer_than_the_core_allows_keeps_the_unsure_samples() {
        let limit = or_core::MAX_KEYFRAMES_PER_CHANNEL;
        let total = limit * 3;
        let measurements: Vec<Measurement> = (0..total)
            .map(|index| Measurement {
                at: RationalTime::new(index as i64, total as u32).unwrap(),
                dx_pixels: index as f32,
                dy_pixels: 0.0,
                // The sample at 90 is the one nobody should trust.
                confidence: if index == 90 { 0.0 } else { 0.9 },
            })
            .collect();
        let kept = decimate(&measurements);
        assert_eq!(kept.len(), limit);
        assert_eq!(kept.first().map(|item| item.dx_pixels), Some(0.0));
        assert_eq!(
            kept.last().map(|item| item.dx_pixels),
            Some((total - 1) as f32)
        );
        assert!(
            kept.iter().any(|item| item.dx_pixels == 90.0),
            "the least confident sample is the one a person needs to see"
        );
        let (x, y): (KeyframeTrack, KeyframeTrack) =
            translation_track(&measurements, Picture::new(1_000, 1_000));
        assert_eq!(x.keyframes.len(), limit);
        assert_eq!(y.keyframes.len(), limit);
    }

    #[test]
    fn a_picture_smaller_than_the_canvas_moves_the_layer_further_than_it_measured() {
        // The renderer stretches a layer's picture across the whole canvas at
        // identity — it samples `settings.crop.xy + input.uv * crop_size`, with
        // no letterbox — so a 960-wide source fills a 1920-wide canvas and one
        // source pixel covers two canvas pixels. Ten pixels of movement in the
        // picture is one per cent of the canvas, and dividing by the CANVAS
        // extent — the obvious reading of "convert pixels into canvas units" —
        // answers half the motion, because the canvas size cancels. The divisor
        // is the picture's own width.
        let measurements = vec![
            Measurement {
                at: RationalTime::zero(),
                dx_pixels: 0.0,
                dy_pixels: 0.0,
                confidence: 1.0,
            },
            Measurement {
                at: RationalTime::new(1, 30).unwrap(),
                dx_pixels: 10.0,
                dy_pixels: 10.0,
                confidence: 1.0,
            },
        ];
        let (x, y) = translation_track(&measurements, Picture::new(960, 540));
        assert_eq!(
            x.keyframes[1].value, 10,
            "ten pixels of a 960-wide picture is one per cent of the canvas it fills"
        );
        // The two axes do NOT share a divisor: a milli-unit is a thousandth of
        // the canvas in that axis, so on a 1920x1080 canvas one vertical
        // milli-unit is 1.08 pixels and one horizontal one is 1.92. Ten pixels
        // down is 10 / 540 of the height, which is 18.5 milli-units.
        assert_eq!(y.keyframes[1].value, -19);
    }

    #[test]
    fn a_layer_scaled_down_moves_less_than_its_picture_travelled() {
        // A picture half the size of the canvas travels half as far on screen,
        // so the same source displacement needs half the canvas correction.
        // Reading the scale as one would double every tracked move on a clip
        // somebody had shrunk — a defect that only appears after two features
        // are used together.
        let measurements = vec![
            Measurement {
                at: RationalTime::zero(),
                dx_pixels: 0.0,
                dy_pixels: 0.0,
                confidence: 1.0,
            },
            Measurement {
                at: RationalTime::new(1, 30).unwrap(),
                dx_pixels: 10.0,
                dy_pixels: 0.0,
                confidence: 1.0,
            },
        ];
        let (x, _) = translation_track(
            &measurements,
            Picture::new(1_000, 1_000).with_scale(500, 1_000),
        );
        assert_eq!(
            x.keyframes[1].value, 5,
            "ten pixels of a picture drawn at half size is five of canvas"
        );
    }

    #[test]
    fn a_canvas_of_no_size_cannot_convert_pixels_into_units() {
        let measurements = vec![Measurement {
            at: RationalTime::zero(),
            dx_pixels: 4.0,
            dy_pixels: 4.0,
            confidence: 1.0,
        }];
        let (x, y) = translation_track(&measurements, Picture::new(0, 0));
        assert!(x.keyframes.is_empty());
        assert!(y.keyframes.is_empty());
    }
}

/// How many patches across and down the frame a whole-frame estimate takes.
///
/// Three by three rather than a single patch in the middle: a hand-held camera
/// is shaken as a rigid body, so every patch sees the same shift, and a patch
/// that does not is following something in the scene. One patch would make that
/// something the answer.
pub const GRID_ACROSS: u32 = 3;

/// The same, down the frame.
pub const GRID_DOWN: u32 = 3;

/// One patch's guess, and how much of the frame agreed with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSample {
    /// Where the patch was taken from, in source pixels.
    pub left: u32,
    pub top: u32,
    /// The shift this patch measured.
    pub translation: Translation,
}

/// Estimates a rigid shift for the whole frame by taking the consensus of a
/// grid of patches.
///
/// The answer is the **median** of the patches that found a confident match,
/// per axis. A mean would be dragged by one patch on a passing car; a median
/// ignores it, because half the frame still moved the way the camera did. The
/// returned confidence is the share of patches that agreed with the median
/// within `agreement_pixels`, so a frame where the grid disagreed reads as a
/// weak estimate rather than a strong wrong one.
pub fn estimate_frame_translation(
    reference: LumaPlane<'_>,
    frame: LumaPlane<'_>,
    options: SearchOptions,
) -> Result<(Translation, Vec<GridSample>), EstimateError> {
    if reference.width() != frame.width() || reference.height() != frame.height() {
        return Err(EstimateError::FrameSizeChanged);
    }
    // Capped rather than left to follow the cell: a patch is a template, and a
    // template twice as large costs four times as much to compare at every
    // candidate offset while measuring the same shift. On a 1080p frame this cap
    // is the difference between 705 ms and 118 ms per frame, with the same
    // answers to the pixel — measured 2026-11-24 by sweeping the cap over
    // 4, 12 and 24 pixel shifts at three working sizes.
    let patch_width = (reference.width() / GRID_ACROSS / 2).min(MAX_PATCH_SIDE);
    let patch_height = (reference.height() / GRID_DOWN / 2).min(MAX_PATCH_SIDE);
    if patch_width < MIN_PATCH_SIDE || patch_height < MIN_PATCH_SIDE {
        return Err(EstimateError::PatchTooSmall);
    }
    let mut samples = Vec::with_capacity((GRID_ACROSS * GRID_DOWN) as usize);
    for column in 0..GRID_ACROSS {
        for row in 0..GRID_DOWN {
            // Centred in its cell rather than at its corner, so the border of
            // the frame is never inside a patch and a camera's dark vignette
            // cannot be mistaken for content.
            let cell_width = reference.width() / GRID_ACROSS;
            let cell_height = reference.height() / GRID_DOWN;
            let left = column * cell_width + (cell_width - patch_width) / 2;
            let top = row * cell_height + (cell_height - patch_height) / 2;
            let Some(patch) = reference.patch(left, top, patch_width, patch_height) else {
                continue;
            };
            let Ok(translation) = estimate_translation(frame, &patch, left, top, options) else {
                continue;
            };
            samples.push(GridSample {
                left,
                top,
                translation,
            });
        }
    }
    if samples.is_empty() {
        return Err(EstimateError::NoOverlap);
    }
    // A patch that matched equally well everywhere has NOT measured a shift: its
    // answer is whichever offset the search happened to try first, which is the
    // corner of the radius. Letting those vote would give a nine-patch grid on a
    // blank wall eight votes for "moved as far as it could" — every flat patch
    // returning the same first-tried offset and agreeing with itself.
    let voters: Vec<&GridSample> = samples
        .iter()
        .filter(|sample| sample.translation.confidence > VOTE_CONFIDENCE)
        .collect();
    // And a minority of patches is not the frame. One textured patch on an
    // otherwise empty frame is exactly the case a grid exists to refuse: an
    // object moving across a blank background is not a camera move, and the
    // honest answer to "where did the frame go" is that this frame cannot say.
    let quorum = samples.len().div_ceil(2);
    if voters.len() < quorum {
        return Ok((
            Translation {
                dx_pixels: 0.0,
                dy_pixels: 0.0,
                confidence: 0.0,
            },
            samples,
        ));
    }
    let dx = median(
        &mut voters
            .iter()
            .map(|s| s.translation.dx_pixels)
            .collect::<Vec<_>>(),
    );
    let dy = median(
        &mut voters
            .iter()
            .map(|s| s.translation.dy_pixels)
            .collect::<Vec<_>>(),
    );
    let agreeing = voters
        .iter()
        .filter(|sample| {
            (sample.translation.dx_pixels - dx).abs() <= AGREEMENT_PIXELS
                && (sample.translation.dy_pixels - dy).abs() <= AGREEMENT_PIXELS
        })
        .count();
    // Both ratios are over the whole grid rather than over the voters alone: a
    // frame where only half the patches could see anything is a weaker estimate
    // than one where all of them could, even when those that could all agree.
    let mean_confidence: f32 = samples
        .iter()
        .map(|sample| sample.translation.confidence)
        .sum::<f32>()
        / samples.len() as f32;
    let agreement = agreeing as f32 / samples.len() as f32;
    Ok((
        Translation {
            dx_pixels: dx,
            dy_pixels: dy,
            // Both halves matter and neither is the answer alone: a grid that
            // all moved the same way but matched nothing in any patch (a
            // textureless wall) has agreement without confidence, and a grid
            // where one patch is certain and the rest are lost has confidence
            // without agreement.
            confidence: (agreement * mean_confidence).clamp(0.0, 1.0),
        },
        samples,
    ))
}

/// How far a patch may be from the median and still count as agreeing.
const AGREEMENT_PIXELS: f32 = 1.5;

/// The confidence below which a patch is treated as having measured nothing.
const VOTE_CONFIDENCE: f32 = 0.02;

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    }
}

#[cfg(test)]
mod grid_tests {
    use super::{EstimateError, SearchOptions, estimate_frame_translation, estimate_translation};
    use crate::luma::LumaPlane;

    /// A deterministic noise plane, so every patch has texture and a shifted
    /// copy has exactly one best match. A picture is textured everywhere; a test
    /// plane has to be too, or the measurement it exercises is the tracker
    /// admitting it has nothing to follow.
    fn noise(width: u32, height: u32) -> Vec<u8> {
        let mut state = 0x2545_f491u32;
        let mut bytes = Vec::with_capacity((width * height) as usize);
        for _ in 0..(width * height) {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            bytes.push((state >> 24) as u8);
        }
        bytes
    }

    /// A `width` by `height` window of `source` whose top left is `(left, top)`.
    fn crop(source: &[u8], source_width: u32, left: u32, top: u32, width: u32) -> Vec<u8> {
        let height = width;
        let mut bytes = Vec::with_capacity((width * height) as usize);
        for row in top..(top + height) {
            let start = (row * source_width + left) as usize;
            bytes.extend_from_slice(&source[start..start + width as usize]);
        }
        bytes
    }

    #[test]
    fn the_whole_frame_follows_the_shift_every_patch_agreed_on() {
        // One noise field, two overlapping windows of it, so no edge is invented
        // anywhere. The reference starts three pixels further right and two
        // further down than the second window, so the content the reference
        // holds appears three pixels to the RIGHT and two UP in the second.
        let field = noise(160, 160);
        let reference_bytes = crop(&field, 160, 3, 8, 96);
        let moved_bytes = crop(&field, 160, 0, 10, 96);
        let reference = LumaPlane::new(96, 96, &reference_bytes).unwrap();
        let moved = LumaPlane::new(96, 96, &moved_bytes).unwrap();
        let (translation, samples) =
            estimate_frame_translation(reference, moved, SearchOptions::default())
                .expect("the frames are the same size");
        assert_eq!(samples.len(), 9, "a three by three grid");
        assert_eq!(translation.dx_pixels, 3.0);
        assert_eq!(translation.dy_pixels, -2.0);
        assert!(
            translation.confidence > 0.5,
            "the whole grid saw one shift, got {}",
            translation.confidence
        );
    }

    #[test]
    fn a_frame_with_one_textured_patch_and_eight_blank_ones_says_it_cannot_tell() {
        // The case a grid exists to refuse: an object crossing an empty frame.
        // Eight patches have nothing to match, so the answer is not the ninth
        // patch's guess.
        let mut reference_bytes = vec![128u8; 96 * 96];
        for row in 40..56 {
            for column in 40..56 {
                reference_bytes[(row * 96 + column) as usize] = 240;
            }
        }
        let mut moved_bytes = vec![128u8; 96 * 96];
        for row in 40..56 {
            for column in 44..60 {
                moved_bytes[(row * 96 + column) as usize] = 240;
            }
        }
        let reference = LumaPlane::new(96, 96, &reference_bytes).unwrap();
        let moved = LumaPlane::new(96, 96, &moved_bytes).unwrap();
        let (translation, samples) =
            estimate_frame_translation(reference, moved, SearchOptions::default()).unwrap();
        assert_eq!(samples.len(), 9);
        assert_eq!(translation.dx_pixels, 0.0);
        assert_eq!(translation.dy_pixels, 0.0);
        assert_eq!(
            translation.confidence, 0.0,
            "a frame without a quorum cannot speak for the camera"
        );
    }

    #[test]
    fn two_frames_of_different_sizes_are_refused() {
        let left = vec![0u8; 64 * 64];
        let right = vec![0u8; 64 * 32];
        assert_eq!(
            estimate_frame_translation(
                LumaPlane::new(64, 64, &left).unwrap(),
                LumaPlane::new(64, 32, &right).unwrap(),
                SearchOptions::default()
            ),
            Err(EstimateError::FrameSizeChanged)
        );
    }

    #[test]
    fn a_frame_too_small_for_a_grid_patch_is_refused() {
        let tiny = vec![0u8; 12 * 12];
        assert_eq!(
            estimate_frame_translation(
                LumaPlane::new(12, 12, &tiny).unwrap(),
                LumaPlane::new(12, 12, &tiny).unwrap(),
                SearchOptions::default()
            ),
            Err(EstimateError::PatchTooSmall)
        );
    }

    #[test]
    fn a_single_patch_estimate_is_unchanged_by_the_grid_being_added() {
        // The per-patch entry point is what a user-chosen patch uses, and the
        // grid is built on it: its arithmetic must not have moved.
        let field = noise(96, 96);
        let plane = LumaPlane::new(96, 96, &field).unwrap();
        let patch = plane.patch(16, 16, 16, 16).unwrap();
        let translation =
            estimate_translation(plane, &patch, 16, 16, SearchOptions::default()).unwrap();
        assert_eq!(translation.dx_pixels, 0.0);
        assert_eq!(translation.dy_pixels, 0.0);
        assert!(translation.confidence > 0.5);
    }
}

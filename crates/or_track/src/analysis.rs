//! Walking a clip's frames and answering with channels.
//!
//! The estimator above works on two planes at a time and knows nothing about
//! clips, decoders or time. This module is where those meet: it asks a
//! [`FrameSource`] for frames at chosen instants, measures between consecutive
//! ones, and returns the keyframe channels a project can store.
//!
//! # Why the source is a trait and not a decoder
//!
//! A decoder lives in `or_media`, which links ffmpeg; this crate must build and
//! test without it. So the walk is written against the smallest thing that could
//! possibly work — something that hands out a luma plane for an instant — and
//! the bridge wraps a decode session in it. Every lane below therefore runs on
//! synthetic planes, and the part that touches a real file is the part with no
//! arithmetic in it.

use crate::estimate::{EstimateError, SearchOptions, estimate_frame_translation};
use crate::luma::{OwnedPlane, working_factor};
use crate::stabilise::{StabiliseError, StabiliseOptions, corrected_measurements, stabilise};
use crate::{Measurement, translation_track};
use or_core::{KeyframeTrack, RationalTime, Transform};
use std::fmt;

/// Anything that can hand out one frame's luma at a given instant.
///
/// `None` means the source has no frame at or before that instant — past the end
/// of the clip, or a decode that failed for that position. The walk treats it as
/// a gap and stops rather than inventing a still frame.
pub trait FrameSource {
    /// The luma of the frame covering `at`, and the size of the source picture.
    fn frame_at(&mut self, at: RationalTime) -> Result<Option<(RationalTime, OwnedPlane)>, String>;
}

/// What to measure, and how often.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalysisOptions {
    /// Sample every `stride` frames rather than every frame.
    ///
    /// The core allows at most `MAX_KEYFRAMES_PER_CHANNEL` points on a channel,
    /// so a two-minute clip at 30 fps cannot store one per frame whatever this
    /// says. A stride keeps the walk's cost proportional to what can be stored
    /// while leaving the decimation to drop the uncertain remainder.
    pub stride_frames: u32,
    /// How far to look for the shift between two samples.
    pub search: SearchOptions,
    /// The frame rate the sample times are built from.
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    /// The most pixels the frame may be compared at, before the working factor.
    pub target_pixels: u32,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self {
            stride_frames: 1,
            search: SearchOptions::default(),
            frame_rate_numerator: 30,
            frame_rate_denominator: 1,
            // A quarter of a megapixel: the box-averaged plane keeps enough
            // texture for a search to lock on and drops the cost of one frame
            // from a billion comparisons to a few million.
            target_pixels: 250_000,
        }
    }
}

/// Why an analysis could not be completed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnalysisError {
    /// The clip has fewer samples than a path needs.
    TooFewFrames,
    /// The estimator refused a pair of frames.
    Estimate(EstimateError),
    /// The stabiliser refused the measurements.
    Stabilise(StabiliseError),
    /// The source could not be read.
    Source(String),
    /// The sample times could not be built from the frame rate.
    FrameRate,
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewFrames => formatter.write_str("the clip is too short to measure"),
            Self::Estimate(error) => write!(formatter, "{error}"),
            Self::Stabilise(error) => write!(formatter, "{error}"),
            Self::Source(message) => write!(formatter, "{message}"),
            Self::FrameRate => formatter.write_str("the frame rate is not usable"),
        }
    }
}

impl std::error::Error for AnalysisError {}

impl From<EstimateError> for AnalysisError {
    fn from(error: EstimateError) -> Self {
        Self::Estimate(error)
    }
}

impl From<StabiliseError> for AnalysisError {
    fn from(error: StabiliseError) -> Self {
        Self::Stabilise(error)
    }
}

/// The channels an analysis produced, and what it saw.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisResult {
    /// The horizontal channel, in canvas milli-units.
    pub x_milli_canvas: KeyframeTrack,
    /// The vertical channel.
    pub y_milli_canvas: KeyframeTrack,
    /// One entry per sample the walk actually measured, before decimation.
    pub measurements: Vec<Measurement>,
    /// The frame size the measurements were taken on, in source pixels.
    pub source_width: u32,
    pub source_height: u32,
    /// What the downscale divided by, so a caller can say how precise the
    /// answer is: the shift is accurate to this many source pixels.
    pub working_factor: u32,
    /// The instants where the source had nothing, in the order they were asked
    /// for. A gap is reported rather than silently bridged.
    pub gaps: Vec<RationalTime>,
}

/// Samples `source` across `duration` and returns the channels that follow it.
///
/// Each sample is measured against the **frame before it**, then accumulated: a
/// measurement is the step between two consecutive frames and the channel is
/// the running position. Measuring against the first frame instead would be the
/// obvious reading of "where did it go", and it fails twice — the shift grows
/// without bound, so a clip that pans past the search radius stops tracking
/// halfway through, and the cost of the search would have to grow with the
/// length of the clip rather than with how far one frame can move.
///
/// The price of consecutive matching is drift: each step's error is added to the
/// path and never corrected later, so a long clip slowly walks away from where
/// it should be. That is the honest failure — a person can see a track walk off
/// and fix it, while a self-confirming tracker looks perfect and is wrong.
pub fn analyse_translation(
    source: &mut impl FrameSource,
    duration: RationalTime,
    drawing: crate::Picture,
    options: AnalysisOptions,
) -> Result<AnalysisResult, AnalysisError> {
    if options.frame_rate_numerator == 0 || options.frame_rate_denominator == 0 {
        return Err(AnalysisError::FrameRate);
    }
    let rate =
        or_core::RationalRate::new(options.frame_rate_numerator, options.frame_rate_denominator)
            .map_err(|_| AnalysisError::FrameRate)?;
    let total_frames = rate
        .frame_index_floor(duration)
        .map_err(|_| AnalysisError::FrameRate)?;
    let stride = u64::from(options.stride_frames.max(1));
    let mut measurements = Vec::new();
    let mut gaps = Vec::new();
    // The previous frame, not the first: see the doc above for why the walk
    // accumulates steps rather than measuring against one reference.
    let mut previous: Option<OwnedPlane> = None;
    let mut working_factor = 1u32;
    let mut source_size = (0u32, 0u32);
    // The running position, in source pixels, which is what the channels hold.
    let mut position = (0.0f32, 0.0f32);
    let mut index = 0u64;
    while index <= total_frames {
        let at = match rate.frame_time(index) {
            Ok(time) => time,
            Err(_) => return Err(AnalysisError::FrameRate),
        };
        let Some((frame_time, plane)) = source.frame_at(at).map_err(AnalysisError::Source)? else {
            gaps.push(at);
            // A gap breaks the chain: the next frame has nothing to be compared
            // against, so it becomes a fresh reference rather than being
            // measured across the hole. The channel keeps its last position, and
            // the gap is named, so a caller can see there is a hole rather than
            // a jump.
            previous = None;
            index += stride;
            continue;
        };
        // The first frame taken decides the resolution: every later comparison
        // has to be on planes of the same size, so a factor chosen per frame
        // would make consecutive planes incomparable.
        if source_size == (0, 0) {
            working_factor = options.working_factor_for(plane.width(), plane.height());
            source_size = (plane.width(), plane.height());
        }
        let Some(scaled) = plane.view().downscale(working_factor) else {
            return Err(AnalysisError::Estimate(EstimateError::PatchTooSmall));
        };
        match &previous {
            None => {
                // The first frame of a run measures zero, and that zero is a
                // keyframe like any other. Without it the channel's first sample
                // would be the offset of the SECOND frame, and `sample_at` holds
                // the first value before the first keyframe — so the clip would
                // snap to a shake it has not reached yet on its first frame.
                measurements.push(Measurement {
                    at: frame_time,
                    dx_pixels: position.0,
                    dy_pixels: position.1,
                    confidence: 1.0,
                });
            }
            Some(previous_plane) => {
                // The radius a caller asks for is in SOURCE pixels, and the
                // search runs on the working plane: dividing is what keeps one
                // number meaning the same thing whatever factor this clip's
                // resolution happened to produce. Rounded up, so a caller who
                // asked for twenty-four pixels of reach does not silently get
                // twenty-one because the frame was downscaled by three.
                let search = crate::SearchOptions {
                    radius_pixels: options.search.radius_pixels.div_ceil(working_factor),
                };
                let (translation, _) =
                    estimate_frame_translation(previous_plane.view(), scaled.view(), search)?;
                // Back into source pixels before accumulating, so the position
                // is in the units the channels are converted from and a later
                // change of factor cannot rescale a path that is already
                // recorded.
                position.0 += translation.dx_pixels * working_factor as f32;
                position.1 += translation.dy_pixels * working_factor as f32;
                measurements.push(Measurement {
                    // The sample's own time, and the start of the clip rather
                    // than the start of the file: the channels are keyed at clip
                    // time, so a caller trimming a clip does not have to shift
                    // them afterwards.
                    at: frame_time,
                    dx_pixels: position.0,
                    dy_pixels: position.1,
                    confidence: translation.confidence,
                });
            }
        }
        previous = Some(scaled);
        index += stride;
    }
    // Two points, not one: a single sample is a position with no motion, and a
    // channel holding a single keyframe would claim the clip is animated when
    // everything the walk learned is that it saw one frame.
    if measurements.len() < 2 {
        return Err(AnalysisError::TooFewFrames);
    }
    let picture = crate::Picture {
        source_width: source_size.0,
        source_height: source_size.1,
        ..drawing
    };
    let (x_milli_canvas, y_milli_canvas) = translation_track(&measurements, picture);
    Ok(AnalysisResult {
        x_milli_canvas,
        y_milli_canvas,
        measurements,
        source_width: source_size.0,
        source_height: source_size.1,
        working_factor,
        gaps,
    })
}

impl AnalysisOptions {
    /// The whole-factor downscale this walk will use for a picture of that size.
    pub fn working_factor_for(self, width: u32, height: u32) -> u32 {
        working_factor(width, height, self.target_pixels)
    }
}

/// The channels that hold a shot still, from the same walk.
///
/// Stabilising is analysis plus a subtraction, so it is offered here rather than
/// in the bridge: the only difference from [`analyse_translation`] is which
/// curve is written, and a caller that could track but not stabilise would have
/// to re-implement the walk to get the second half.
pub fn analyse_stabilisation(
    source: &mut impl FrameSource,
    duration: RationalTime,
    drawing: crate::Picture,
    analysis: AnalysisOptions,
    stabilise_options: StabiliseOptions,
) -> Result<AnalysisResult, AnalysisError> {
    let mut tracked = analyse_translation(source, duration, drawing, analysis)?;
    let path = stabilise(&tracked.measurements, stabilise_options)?;
    let corrections = corrected_measurements(&tracked.measurements, &path);
    let picture = crate::Picture {
        source_width: tracked.source_width,
        source_height: tracked.source_height,
        ..drawing
    };
    let (x, y) = translation_track(&corrections, picture);
    tracked.x_milli_canvas = x;
    tracked.y_milli_canvas = y;
    tracked.measurements = corrections;
    Ok(tracked)
}

/// Turns an analysis into the animation a clip should be given.
///
/// Two things about the core's sampling shape this function:
///
/// * A channel REPLACES the value it animates rather than adding to it —
///   `ClipAnimation::sample` builds `Transform { x_milli_canvas:
///   self.x_milli_canvas.sample_at(elapsed, transform.x_milli_canvas), .. }`, so
///   a keyframe of `0` means the layer sits at the canvas centre, not that it
///   stays where the operator put it. The measurements are therefore OFFSETS
///   from the reference frame, and this function adds `base` back in. Writing
///   the offsets straight through would move every tracked layer by whatever
///   its own position happened to be.
/// * The channels REPLACE those the clip already carried, because merging into
///   an existing animation would leave a hand-made nudge and a tracked path on
///   one channel with no way to tell which keyframe came from where.
///
/// The scale, rotation, opacity and mask channels are left empty on purpose:
/// this crate measured a translation and has nothing to say about the rest.
pub fn transform_with_channels(
    base: Transform,
    x_milli_canvas: &KeyframeTrack,
    y_milli_canvas: &KeyframeTrack,
) -> or_core::ClipAnimation {
    or_core::ClipAnimation {
        x_milli_canvas: offset_track(x_milli_canvas, base.x_milli_canvas),
        y_milli_canvas: offset_track(y_milli_canvas, base.y_milli_canvas),
        ..or_core::ClipAnimation::default()
    }
}

/// Shifts every keyframe of `track` by `offset`, keeping its instants and
/// easings.
///
/// A track with no keyframes stays empty rather than gaining one at `offset`:
/// an empty channel is what tells the core the clip is not animated on that
/// axis, and a single keyframe would turn a static clip into an animated one
/// that happens to be flat.
fn offset_track(track: &KeyframeTrack, offset: i32) -> KeyframeTrack {
    let mut shifted = track.clone();
    for keyframe in &mut shifted.keyframes {
        keyframe.value = keyframe.value.saturating_add(offset).clamp(
            -or_core::MAX_TRANSFORM_POSITION_MILLI_CANVAS,
            or_core::MAX_TRANSFORM_POSITION_MILLI_CANVAS,
        );
    }
    shifted
}

/// The instants a walk will ask for, in order.
///
/// Exposed so a caller can size a progress report or a budget without running
/// the analysis first.
pub fn sample_times(
    duration: RationalTime,
    options: AnalysisOptions,
) -> Result<Vec<RationalTime>, AnalysisError> {
    if options.frame_rate_numerator == 0 || options.frame_rate_denominator == 0 {
        return Err(AnalysisError::FrameRate);
    }
    let rate =
        or_core::RationalRate::new(options.frame_rate_numerator, options.frame_rate_denominator)
            .map_err(|_| AnalysisError::FrameRate)?;
    let total_frames = rate
        .frame_index_floor(duration)
        .map_err(|_| AnalysisError::FrameRate)?;
    let stride = u64::from(options.stride_frames.max(1));
    let mut times = Vec::new();
    let mut index = 0u64;
    while index <= total_frames {
        times.push(
            rate.frame_time(index)
                .map_err(|_| AnalysisError::FrameRate)?,
        );
        index += stride;
    }
    Ok(times)
}

#[cfg(test)]
mod tests_support {
    use super::FrameSource;
    use crate::luma::OwnedPlane;
    use or_core::RationalTime;

    /// Space between the field's edge and a window's home position.
    ///
    /// A lane whose shift is a POSITION — the whole pan, frame by frame — needs
    /// this to be at least as large as the pan it walks; a lane whose shift is a
    /// fixed step needs only one step's worth.
    const MARGIN: u32 = 128;

    pub struct Synthetic {
        pub field: Vec<u8>,
        pub field_width: u32,
        pub side: u32,
        pub shift: fn(u64) -> (u32, u32),
        pub seen: Vec<RationalTime>,
        pub missing: Vec<u64>,
    }

    impl Synthetic {
        pub fn new(side: u32, shift: fn(u64) -> (u32, u32)) -> Self {
            // Wide enough that the largest offset any lane asks for still leaves
            // a whole window inside the field, so no lane is measuring an edge.
            // `MARGIN` is the space on each side of the window's home position.
            let field_width = side + 2 * MARGIN;
            let mut state = 0x2545_f491u32;
            let field = (0..(field_width * field_width))
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 24) as u8
                })
                .collect();
            Self {
                field,
                field_width,
                side,
                shift,
                seen: Vec::new(),
                missing: Vec::new(),
            }
        }

        fn crop(&self, left: u32, top: u32) -> OwnedPlane {
            let mut bytes = Vec::with_capacity((self.side * self.side) as usize);
            for row in top..(top + self.side) {
                let start = (row * self.field_width + left) as usize;
                bytes.extend_from_slice(&self.field[start..start + self.side as usize]);
            }
            OwnedPlane::empty().with_bytes(self.side, self.side, bytes)
        }
    }

    impl FrameSource for Synthetic {
        fn frame_at(
            &mut self,
            at: RationalTime,
        ) -> Result<Option<(RationalTime, OwnedPlane)>, String> {
            self.seen.push(at);
            let index = self.seen.len() as u64 - 1;
            if self.missing.contains(&index) {
                return Ok(None);
            }
            let (dx, dy) = (self.shift)(index);
            // The window's home position is `MARGIN` in from the field's edge,
            // so a shift of up to `MARGIN` still leaves a whole window inside.
            Ok(Some((at, self.crop(MARGIN - dx, MARGIN - dy))))
        }
    }

    pub fn synthetic(side: u32, shift: fn(u64) -> (u32, u32)) -> Synthetic {
        Synthetic::new(side, shift)
    }

    pub fn still(_index: u64) -> (u32, u32) {
        (0, 0)
    }

    /// A steady diagonal pan, one pixel right and one every other frame down.
    ///
    /// Bounded because the synthetic field is finite: a crop that ran off it
    /// would be an edge the estimator could match against, which is the one
    /// thing a shift lane must not have.
    pub fn panning(index: u64) -> (u32, u32) {
        let index = index.min(12) as u32;
        (index, index / 2)
    }

    /// The same pan with a three-pixel shake on top, which is what a stabiliser
    /// is for: the pan is the move the operator wanted and the shake is not.
    pub fn shaking(index: u64) -> (u32, u32) {
        let shake: i32 = match index % 4 {
            1 => 3,
            3 => -3,
            _ => 0,
        };
        let index = index.min(12) as i32;
        ((index + shake).max(0) as u32, (index / 2) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::{panning, shaking, still, synthetic};
    use super::{
        AnalysisError, AnalysisOptions, analyse_stabilisation, analyse_translation, sample_times,
        transform_with_channels,
    };
    use crate::Picture;
    use crate::stabilise::StabiliseOptions;
    use or_core::{RationalTime, Transform};

    /// The root-mean-square of the frame-to-frame change of a path, which is
    /// what "a shaky shot" means numerically.
    fn jitter(path: &[f32]) -> f32 {
        let deltas: Vec<f32> = path.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let mean = deltas.iter().sum::<f32>() / deltas.len() as f32;
        let variance = deltas
            .iter()
            .map(|delta| (delta - mean) * (delta - mean))
            .sum::<f32>()
            / deltas.len() as f32;
        variance.sqrt()
    }

    fn duration() -> RationalTime {
        RationalTime::new(12, 1).expect("twelve seconds is representable")
    }

    /// One frame per second, so a twelve-second lane is thirteen samples rather
    /// than three hundred and one: the arithmetic under test does not depend on
    /// the rate, and a lane that took thirty seconds would not be run.
    fn slow() -> AnalysisOptions {
        AnalysisOptions {
            frame_rate_numerator: 1,
            frame_rate_denominator: 1,
            ..AnalysisOptions::default()
        }
    }

    fn base_opacity() -> or_core::Opacity {
        or_core::Opacity::OPAQUE
    }

    #[test]
    fn a_still_shot_produces_a_flat_channel_that_says_the_layer_did_not_move() {
        let mut source = synthetic(96, still);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("a still shot is measurable");
        assert!(!result.x_milli_canvas.is_empty());
        assert!(
            result
                .x_milli_canvas
                .keyframes
                .iter()
                .all(|keyframe| keyframe.value == 0),
            "a still shot must not invent a shift"
        );
        assert_eq!(result.source_width, 96, "the plane's own size is reported");
        assert!(result.gaps.is_empty());
    }

    #[test]
    fn a_panning_shot_moves_the_channel_the_way_the_picture_moved() {
        let mut source = synthetic(96, panning);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("a pan is measurable");
        let last = result
            .measurements
            .last()
            .expect("the walk measured something");
        assert!(
            last.dx_pixels > 0.0,
            "content moving right is a positive x, got {}",
            last.dx_pixels
        );
        // The y channel carries the tree's inversion, not the picture's: rows
        // grow downwards and `y_milli_canvas` grows upwards.
        let last_y = result
            .y_milli_canvas
            .keyframes
            .last()
            .expect("a y keyframe")
            .value;
        assert!(
            last_y < 0,
            "content moving down is a negative y_milli_canvas, got {last_y}"
        );
    }

    #[test]
    fn the_reference_frame_is_a_zero_on_the_channel_rather_than_the_first_shift() {
        // Without a zero at the reference instant the channel would hold the
        // second frame's offset on the clip's first frame, because `sample_at`
        // holds the earliest value before the first keyframe.
        let mut source = synthetic(96, panning);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("measurable");
        let first = result.measurements.first().expect("a first measurement");
        assert_eq!(first.at, RationalTime::zero());
        assert_eq!(first.dx_pixels, 0.0);
        assert_eq!(first.dy_pixels, 0.0);
    }

    #[test]
    fn a_pan_longer_than_the_search_radius_is_still_followed_all_the_way() {
        // A steady pan of six pixels a sample for thirteen samples is 72 pixels
        // in total, three times the default search radius of 24. Measuring
        // against the first frame would lose the track the moment the shift
        // passed the radius; measuring against the frame before it never moves
        // more than six pixels in one step, so the whole pan is followed.
        //
        // The working size is left at the source size on purpose: a downscaled
        // plane measures a six-pixel step as two working pixels, and that
        // quantisation is multiplied back out of every step and accumulates.
        // Both facts are real; only one of them is what this lane is about.
        fn long_pan(index: u64) -> (u32, u32) {
            ((index.min(12) * 6) as u32, 0)
        }
        let mut source = synthetic(96, long_pan);
        let result = analyse_translation(
            &mut source,
            duration(),
            Picture::new(96, 96),
            AnalysisOptions {
                target_pixels: 20_000,
                ..slow()
            },
        )
        .expect("a long pan is measurable in steps");
        let walked = result
            .measurements
            .iter()
            .map(|measurement| measurement.dx_pixels)
            .fold(0.0f32, |worst, value| worst.max(value.abs()));
        assert!(
            walked > 24.0,
            "the lane must exceed the search radius to prove anything, walked {walked}"
        );
        let last = result.measurements.last().expect("a last measurement");
        assert!(
            (last.dx_pixels - 72.0).abs() < 4.0,
            "the accumulated position must reach the pan's end, got {}",
            last.dx_pixels
        );
    }

    #[test]
    fn a_gap_is_reported_rather_than_bridged() {
        let mut source = synthetic(96, still);
        source.missing.push(3);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("a hole in the middle is still measurable");
        assert_eq!(result.gaps.len(), 1, "the walk names the instant it missed");
        assert!(
            result.gaps[0] > RationalTime::zero(),
            "the gap is not the first frame"
        );
    }

    #[test]
    fn the_stride_is_honoured_and_reported_through_the_sample_times() {
        let options = AnalysisOptions {
            stride_frames: 4,
            ..slow()
        };
        let times = sample_times(duration(), options).expect("a usable rate");
        assert_eq!(
            times.len(),
            4,
            "twelve frames at a stride of four is four samples"
        );
        let mut source = synthetic(96, still);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), options)
            .expect("measurable");
        assert_eq!(
            source.seen.len(),
            4,
            "the walk asked for exactly the samples the report predicted"
        );
        assert_eq!(result.measurements.len(), 4);
    }

    #[test]
    fn the_working_factor_trades_resolution_for_a_search_that_finishes() {
        let mut source = synthetic(192, still);
        let options = AnalysisOptions {
            target_pixels: 4_096,
            ..slow()
        };
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), options)
            .expect("measurable");
        assert!(
            result.working_factor > 1,
            "a frame far over the target must be divided, got {}",
            result.working_factor
        );
        assert_eq!(
            result.source_width, 192,
            "the reported size is the source's, not the working plane's"
        );
    }

    #[test]
    fn an_unusable_frame_rate_is_refused_before_any_decoding() {
        let mut source = synthetic(96, still);
        let options = AnalysisOptions {
            frame_rate_numerator: 0,
            ..slow()
        };
        assert_eq!(
            analyse_translation(&mut source, duration(), Picture::new(96, 96), options),
            Err(AnalysisError::FrameRate)
        );
        assert!(source.seen.is_empty(), "nothing was decoded");
    }

    #[test]
    fn a_walk_that_sees_one_frame_cannot_describe_a_path() {
        let mut source = synthetic(96, still);
        source.missing.extend(1..=12);
        let options = slow();
        assert_eq!(
            analyse_translation(&mut source, duration(), Picture::new(96, 96), options),
            Err(AnalysisError::TooFewFrames)
        );
    }

    #[test]
    fn a_correction_is_a_track_that_holds_the_shot_still() {
        let mut source = synthetic(96, shaking);
        let result = analyse_stabilisation(
            &mut source,
            duration(),
            Picture::new(96, 96),
            slow(),
            StabiliseOptions::default(),
        )
        .expect("a shaking pan can be stabilised");
        let mut plain = synthetic(96, shaking);
        let tracked = analyse_translation(&mut plain, duration(), Picture::new(96, 96), slow())
            .expect("measurable");
        // What must improve is the PATH, not the correction. A correction is by
        // construction the negative of the shake, so it oscillates exactly as
        // much as the shake does and comparing its magnitude says nothing. The
        // claim worth testing is that the camera the operator ends up with —
        // the measured path plus the correction applied to each frame — is
        // steadier than the one the camera actually walked.
        // A measurement is already a position, because every frame is measured
        // against the one reference: the path is the measurement, not a running
        // sum of it.
        let walked: Vec<f32> = tracked.measurements.iter().map(|m| m.dx_pixels).collect();
        let corrected: Vec<f32> = walked
            .iter()
            .zip(&result.measurements)
            .map(|(position, correction)| position + correction.dx_pixels)
            .collect();
        let raw = jitter(&walked);
        let steadied = jitter(&corrected);
        assert!(
            raw > 0.5,
            "the lane needs a shake to remove, walked jitter {raw}"
        );
        assert!(
            steadied < raw / 2.0,
            "the corrected path must be steadier: {raw} walked, {steadied} corrected"
        );
    }

    #[test]
    fn a_channel_never_writes_a_value_the_validator_would_refuse() {
        let mut source = synthetic(96, panning);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("measurable");
        let base = Transform {
            x_milli_canvas: 100_000,
            y_milli_canvas: -100_000,
            ..Transform::IDENTITY
        };
        let animation =
            transform_with_channels(base, &result.x_milli_canvas, &result.y_milli_canvas);
        for keyframe in animation
            .x_milli_canvas
            .keyframes
            .iter()
            .chain(&animation.y_milli_canvas.keyframes)
        {
            assert!(
                keyframe.value.abs() <= or_core::MAX_TRANSFORM_POSITION_MILLI_CANVAS,
                "a value past the ceiling would be refused by the clip validator"
            );
        }
        assert!(
            animation.is_valid_for_duration(duration()),
            "the whole animation must validate against the clip's own duration"
        );
    }

    #[test]
    fn the_channel_carries_the_layer_position_rather_than_replacing_it() {
        // A channel replaces the value it animates, so a tracked offset written
        // straight through would move the layer by whatever its own position
        // was. The written keyframe must be the sum.
        let mut source = synthetic(96, still);
        let result = analyse_translation(&mut source, duration(), Picture::new(96, 96), slow())
            .expect("measurable");
        let base = Transform {
            x_milli_canvas: 12_345,
            ..Transform::IDENTITY
        };
        let animation =
            transform_with_channels(base, &result.x_milli_canvas, &result.y_milli_canvas);
        assert!(
            animation
                .x_milli_canvas
                .keyframes
                .iter()
                .all(|keyframe| keyframe.value == 12_345),
            "a still tracked clip stays exactly where the operator put it"
        );
        let sampled = animation.sample(base, base_opacity(), RationalTime::zero());
        assert_eq!(sampled.0.x_milli_canvas, 12_345);
    }

    #[test]
    fn an_empty_channel_stays_empty_rather_than_becoming_a_flat_one() {
        let animation = transform_with_channels(
            Transform {
                x_milli_canvas: 500,
                ..Transform::IDENTITY
            },
            &or_core::KeyframeTrack::default(),
            &or_core::KeyframeTrack::default(),
        );
        assert!(
            animation.is_empty(),
            "a clip with nothing to follow must not become animated"
        );
    }
}

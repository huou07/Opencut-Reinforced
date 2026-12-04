//! Local motion estimation: where a patch of picture went, and how to undo a
//! camera's shake.
//!
//! Everything here is arithmetic over luma planes. Nothing in this crate
//! decodes, renders, spawns a process, touches a project or reads a clock: the
//! planes arrive as bytes and the answer leaves as numbers. That boundary is
//! deliberate — a tracker is the part of a stabiliser most likely to be wrong,
//! so it is the part that must be testable without a GPU, a codec or a media
//! file. `crates/or_media` produces the planes and `or_app_bridge` writes the
//! keyframes; this crate only answers "which way did it move".
//!
//! # Why the answer is keyframes rather than a tracking document
//!
//! A track is not a new kind of project state. The place a layer sits is
//! already [`or_core::Transform`], and it already animates through
//! `x_milli_canvas` and `y_milli_canvas` ([`or_core::ClipAnimation`]). A tracker
//! that stored its own point list would be a second answer to "where is this
//! layer", and the compositor would have to decide which one it believed. So
//! [`translation_track`] returns an ordinary [`or_core::KeyframeTrack`], and a
//! tracked clip is indistinguishable from one somebody nudged by hand — which
//! also means every existing edit, undo, trim and export path keeps working
//! without knowing a tracker exists.
//!
//! # What is measured, and what is not
//!
//! This crate measures **translation only**: a horizontal and a vertical shift
//! per frame, plus a confidence. Rotation and scale are not estimated, and the
//! module says so wherever a caller might assume otherwise. That is a real
//! limitation, not a placeholder: a rotated or zooming camera produces a
//! translation estimate that is present, plausible and wrong, which is why
//! [`Translation::confidence`] exists and why the decimation keeps the samples
//! the estimate was least sure of out of the fader that matters least.

mod analysis;
mod estimate;
mod luma;
mod stabilise;

pub use analysis::{
    AnalysisError, AnalysisOptions, AnalysisResult, FrameSource, analyse_stabilisation,
    analyse_translation, sample_times, transform_with_channels,
};
pub use estimate::{
    EstimateError, GRID_ACROSS, GRID_DOWN, GridSample, Picture, SearchOptions, decimate,
    estimate_frame_translation, estimate_translation, track_translation, translation_track,
};
pub use luma::{LumaPlane, OwnedPlane, luma_of, working_factor};
pub use stabilise::{
    Correction, StabiliseError, StabiliseOptions, StabilisedPath, as_translation,
    corrected_measurements, smoothest_path, stabilise,
};

use or_core::RationalTime;

/// The smallest patch side a track will accept, in pixels.
///
/// Below this the patch holds too few independent samples to tell a shift from
/// noise, and a tracker that answered anyway would be inventing motion.
pub const MIN_PATCH_SIDE: u32 = 8;

/// The largest side of one grid patch, in pixels.
///
/// A patch is a template, and the cost of comparing it at every candidate offset
/// grows with its AREA while the shift it measures does not. Capping the side
/// keeps the grid's cost per frame bounded without changing its answer: on a
/// 1080p frame, a cap of 512 px costs 705 ms per frame and a cap of 48 px costs
/// 118 ms, with the same estimate to the pixel for shifts of 4, 12 and 24.
pub const MAX_PATCH_SIDE: u32 = 48;

/// The furthest the search looks in one frame, in pixels.
///
/// A camera shake bigger than this between two frames is a cut or a whip pan,
/// and reporting it as motion would drag the whole clip after it. Beyond the
/// limit the estimate is refused rather than clamped, so the caller sees a gap.
pub const MAX_SEARCH_RADIUS_PIXELS: u32 = 96;

/// The default search radius: roughly a hand-held shake at 1080p.
pub const DEFAULT_SEARCH_RADIUS_PIXELS: u32 = 24;

/// One measured frame-to-frame shift.
///
/// `dx_pixels` and `dy_pixels` are the distance the patch moved **down and to
/// the right in the image**, in source pixels. The sign convention follows the
/// picture, not the coordinate system: a subject walking right returns a
/// positive `dx`, and converting that into a layer translation is
/// [`translation_track`]'s job, because that is where the canvas size and the
/// y-down/y-up inversion are known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measurement {
    /// Where the patch was in the clip's own time.
    pub at: RationalTime,
    /// Horizontal shift, in source pixels, positive to the right.
    pub dx_pixels: f32,
    /// Vertical shift, in source pixels, positive downwards.
    pub dy_pixels: f32,
    /// How much better the winning shift was than its neighbours, in `0..=1`.
    pub confidence: f32,
}

/// Where a patch was found in one frame.
///
/// Separate from [`Measurement`] because a measurement also knows what time it
/// belongs to, while this is what the estimator returns for a single frame: the
/// clock is the caller's to attach, since the estimator never sees one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Translation {
    /// Horizontal shift, in source pixels, positive to the right.
    pub dx_pixels: f32,
    /// Vertical shift, in source pixels, positive downwards.
    pub dy_pixels: f32,
    /// How much better the winning shift was than its neighbours, in `0..=1`.
    ///
    /// Zero means the patch matched equally well at more than one offset — a
    /// flat wall, a repeating pattern — and the answer is a guess the caller
    /// should weigh rather than trust.
    pub confidence: f32,
}

impl Translation {
    /// No movement, and no doubt about it.
    pub const NONE: Self = Self {
        dx_pixels: 0.0,
        dy_pixels: 0.0,
        confidence: 1.0,
    };

    /// Whether the estimate is sure enough to be worth recording.
    ///
    /// A threshold rather than a filter: the caller decides what to do with an
    /// unsure estimate, because dropping it here would leave the next frame's
    /// accumulated path starting from the wrong place.
    pub fn is_confident(self, threshold: f32) -> bool {
        self.confidence >= threshold
    }
}

/// Whether a whole-frame estimate takes a grid of patches rather than one.
///
/// Reported rather than hard-coded at the call sites that describe the feature,
/// so the claim in the docs and the behaviour of the estimator cannot drift.
pub const fn uses_grid() -> bool {
    GRID_ACROSS > 1 && GRID_DOWN > 1
}

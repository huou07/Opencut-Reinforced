//! A transition preview has to be a frame the export would also draw.
//!
//! The picker's job is to answer "what does this join look like", and the only
//! answer that cannot lie is the renderer's own output. These lanes pin the two
//! properties that make it true: the frame comes from the real transition pass,
//! and the progress it was asked for is the progress it drew.

use or_core::TransitionKind;
use or_render::transition_preview;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 36;

/// How many pixels the frame still shows at all.
///
/// Right for the wipe family, which CLEARS what has not arrived, and wrong for a
/// dissolve, which SCALES opacity instead — see [`opacity`].
fn visible_pixels(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 0)
        .count()
}

/// The opacity the frame carries in total, as a fraction of a full frame.
///
/// A dissolve does not delete pixels; it multiplies their alpha, so counting
/// non-zero pixels answers "has anything been cleared" and reports a half-way
/// dissolve as complete. Measured before this existed: 2 304 of 2 304 pixels
/// "visible" at half progress, which is a lane that cannot tell 50 % from 100 %.
fn opacity(pixels: &[u8]) -> f32 {
    let total: u64 = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u64::from(pixel[3]))
        .sum();
    total as f32 / (pixels.len() / 4 * 255) as f32
}

#[test]
fn a_dissolve_arrives_from_nothing_to_everything() {
    let at_start = transition_preview(TransitionKind::CrossDissolve, 0, WIDTH, HEIGHT).unwrap();
    let at_middle =
        transition_preview(TransitionKind::CrossDissolve, 5_000, WIDTH, HEIGHT).unwrap();
    let at_end = transition_preview(TransitionKind::CrossDissolve, 10_000, WIDTH, HEIGHT).unwrap();

    assert_eq!(
        opacity(&at_start),
        0.0,
        "a dissolve at no progress is a frame nothing has arrived in yet"
    );
    assert_eq!(
        visible_pixels(&at_end),
        (WIDTH * HEIGHT) as usize,
        "a dissolve at full progress is the whole picture"
    );
    // Half way is a FRACTION of the opacity, not a switch: the first version of
    // this lane counted non-zero pixels, and a dissolve scales alpha rather than
    // clearing it, so half progress read as 2 304 of 2 304.
    let middle = opacity(&at_middle);
    assert!(
        (middle - 0.5).abs() < 0.01,
        "a half-way dissolve must carry half the opacity, got {middle}"
    );
}

#[test]
fn a_wipe_reveals_more_of_the_frame_the_further_it_has_gone() {
    let quarter =
        visible_pixels(&transition_preview(TransitionKind::Wipe, 2_500, WIDTH, HEIGHT).unwrap());
    let half =
        visible_pixels(&transition_preview(TransitionKind::Wipe, 5_000, WIDTH, HEIGHT).unwrap());
    let three_quarters =
        visible_pixels(&transition_preview(TransitionKind::Wipe, 7_500, WIDTH, HEIGHT).unwrap());

    assert!(
        quarter < half && half < three_quarters,
        "a wipe must reveal more as it goes: {quarter} then {half} then {three_quarters}"
    );
}

#[test]
fn the_frame_is_the_size_that_was_asked_for() {
    let pixels = transition_preview(TransitionKind::IrisCircle, 5_000, WIDTH, HEIGHT).unwrap();
    assert_eq!(pixels.len(), (WIDTH * HEIGHT * 4) as usize);
}

#[test]
fn a_progress_past_the_end_is_refused_rather_than_clamped() {
    // A caller asking for 10 001 basis points has a unit bug, and a clamp would
    // report a picture that is not the one it asked for.
    assert!(transition_preview(TransitionKind::Wipe, 10_001, WIDTH, HEIGHT).is_err());
}

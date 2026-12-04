//! The join drawn over the clip's own picture rather than a reference swatch.
//!
//! A picker that shows a checkerboard answers "what does a burn look like in
//! general". A person choosing how THEIR cut arrives is asking a narrower
//! question, and the three pieces that make it answerable are pinned here:
//!
//! - the join runs over pixels the caller supplies, at the caller's size, and
//!   refuses a buffer that is not the size it was told;
//! - the decoder's NV12 layout converts to the RGBA the pass consumes with the
//!   documented BT.709 coefficients — pinned against a grey ramp, because a
//!   wrong coefficient is a slightly wrong colour that no lane would notice by
//!   comparing pictures to themselves;
//! - a full-size frame fits into a swatch by AVERAGING. Nearest-neighbour would
//!   make a fine grid vanish into whichever pixel the sample happened to land
//!   on, which is the difference between a thumbnail and a lie about the frame.

use or_core::TransitionKind;
use or_render::{nv12_to_rgba, resample_rgba, transition_preview_from};

const WIDTH: u32 = 8;
const HEIGHT: u32 = 8;

/// A picture whose every pixel is different, so a resample cannot pass by
/// accident.
fn ramp() -> Vec<u8> {
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let index = ((y * WIDTH + x) * 4) as usize;
            pixels[index] = (x * 32) as u8;
            pixels[index + 1] = (y * 32) as u8;
            pixels[index + 2] = 64;
            pixels[index + 3] = 255;
        }
    }
    pixels
}

#[test]
fn the_join_runs_over_the_pixels_it_was_given() {
    let pixels = ramp();
    let over = transition_preview_from(
        WIDTH,
        HEIGHT,
        &pixels,
        TransitionKind::CrossDissolve,
        10_000,
    )
    .expect("the pass runs");
    // A dissolve at its end is the incoming picture intact, so the caller's own
    // colours have to survive the pass.
    assert_eq!(over.len(), pixels.len());
    assert_eq!(
        &over[..],
        &pixels[..],
        "a finished dissolve draws the picture it was given"
    );
}

#[test]
fn a_picture_that_is_not_the_size_it_claims_is_refused() {
    let short = vec![0u8; 16];
    assert!(
        transition_preview_from(WIDTH, HEIGHT, &short, TransitionKind::CrossDissolve, 5_000)
            .is_err(),
        "a buffer smaller than the size it was given cannot be a frame"
    );
}

#[test]
fn a_progress_past_the_end_is_refused() {
    let pixels = ramp();
    assert!(
        transition_preview_from(
            WIDTH,
            HEIGHT,
            &pixels,
            TransitionKind::CrossDissolve,
            10_001
        )
        .is_err(),
        "ten thousand basis points is the end of a join"
    );
}

/// One grey frame in the decoder's NV12 layout: luma everywhere, neutral chroma.
fn neutral_nv12(luma: u8) -> Vec<u8> {
    let mut bytes = vec![luma; (WIDTH * HEIGHT) as usize];
    bytes.extend(std::iter::repeat_n(128u8, (WIDTH * HEIGHT / 2) as usize));
    bytes
}

#[test]
fn nv12_converts_through_the_documented_coefficients() {
    // BT.709 limited range pins three points, and all three matter: black sits at
    // 16, white at 235, and the curve between them is 1.164 rather than 1.0.
    // Testing only the midpoint would accept a FULL-range mapping, which is the
    // mistake that makes a preview look washed out beside the exported picture.
    for (luma, expected) in [(16u8, 0i32), (40, 28), (126, 128), (235, 255)] {
        let rgba = nv12_to_rgba(WIDTH, HEIGHT, &neutral_nv12(luma)).expect("the conversion runs");
        assert_eq!(rgba.len(), (WIDTH * HEIGHT * 4) as usize);
        for pixel in rgba.as_chunks::<4>().0 {
            for channel in &pixel[..3] {
                assert!(
                    (i32::from(*channel) - expected).abs() <= 2,
                    "luma {luma} converted to {pixel:?}, which is not {expected} in every channel"
                );
            }
            assert_eq!(pixel[3], 255, "converted pixels are opaque");
        }
    }
}

#[test]
fn a_short_nv12_buffer_is_refused() {
    let bytes = vec![126u8; (WIDTH * HEIGHT) as usize];
    assert!(
        nv12_to_rgba(WIDTH, HEIGHT, &bytes).is_err(),
        "luma without its chroma is not a frame"
    );
}

#[test]
fn resampling_averages_instead_of_picking_one_pixel() {
    // A one-pixel checkerboard: averaging gives flat grey, nearest-neighbour
    // gives back the checkerboard, so the two are distinguishable at a glance.
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let index = ((y * WIDTH + x) * 4) as usize;
            let value = if (x + y) % 2 == 0 { 0 } else { 255 };
            pixels[index] = value;
            pixels[index + 1] = value;
            pixels[index + 2] = value;
            pixels[index + 3] = 255;
        }
    }
    let small = resample_rgba(WIDTH, HEIGHT, &pixels, 2, 2).expect("the resample runs");
    for pixel in small.as_chunks::<4>().0 {
        assert!(
            (i32::from(pixel[0]) - 128).abs() <= 4,
            "a one-pixel checkerboard averaged to {}, which is a sample rather than an average",
            pixel[0]
        );
    }
}

#[test]
fn resampling_refuses_a_buffer_of_the_wrong_size() {
    let pixels = vec![0u8; 16];
    assert!(
        resample_rgba(WIDTH, HEIGHT, &pixels, 2, 2).is_err(),
        "a resample cannot read a frame it was not given"
    );
}

//! The VHS look on the device must draw the same bytes as on the CPU.
//!
//! Every address in this effect is an integer — a chroma displacement clamped at the
//! frame edges, and a per-row darkening factor — so there is no sampling involved and
//! byte identity is the standard, not a tolerance. Green and alpha are never displaced;
//! only red and blue are, which is why a fixture needs structure in all three channels.

mod support;

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 73;
const HEIGHT: u32 = 47;

/// A picture whose rows differ from each other, so a mistake about ROW PARITY shows up,
/// and whose columns differ, so a displacement in the wrong direction shows up.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        let a = if x < 4 {
            255_u8
        } else {
            ((x * 5 + y * 7) % 255 + 1) as u8
        };
        pixel[0] = (((x * 7 + y) % 256) as u8).min(a);
        pixel[1] = (((x + y * 11) % 256) as u8).min(a);
        pixel[2] = (((x * 3 + y * 5) % 256) as u8).min(a);
        pixel[3] = a;
    }
    pixels
}

fn expected(chroma_shift_milli: u32, scanline_basis_points: u16) -> Vec<u8> {
    process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::Vhs {
            chroma_shift_milli,
            scanline_basis_points,
        }],
        &[],
    )
    .expect("the CPU pipeline draws the VHS look")
}

fn differing(left: &[u8], right: &[u8]) -> (usize, i32) {
    let mut count = 0_usize;
    let mut worst = 0_i32;
    for (a, b) in left.iter().zip(right.iter()) {
        if a != b {
            count += 1;
            worst = worst.max((i32::from(*a) - i32::from(*b)).abs());
        }
    }
    (count, worst)
}

/// The product's own preset: a small chroma shift with visible scanlines.
#[test]
fn vhs_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(3_000, 4_000);
    let gpu = device
        .render_vhs_rgba(WIDTH, HEIGHT, &picture(), 3_000, 4_000)
        .expect("the device draws the VHS look");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device VHS changed {count} bytes, worst by {worst}"
    );
}

/// A displacement wider than the frame, where every read clamps to an edge.
#[test]
fn a_vhs_shift_wider_than_the_frame_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    // `chroma_shift_milli` is bounded at 100 000 by the effect's own schema, so the
    // widest legal shift is what this lane may ask for.
    let cpu = expected(90_000, 2_000);
    let gpu = device
        .render_vhs_rgba(WIDTH, HEIGHT, &picture(), 90_000, 2_000)
        .expect("the device draws the VHS look");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a wide VHS shift changed {count} bytes, worst by {worst}"
    );
}

/// Scanlines only, at full strength: the row-parity half alone.
#[test]
fn scanlines_alone_are_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(0, 10_000);
    let gpu = device
        .render_vhs_rgba(WIDTH, HEIGHT, &picture(), 0, 10_000)
        .expect("the device draws the scanlines");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device scanlines changed {count} bytes, worst by {worst}"
    );
}

/// Neutral VHS is the identity on both paths.
#[test]
fn a_neutral_vhs_changes_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let source = picture();
    let gpu = device
        .render_vhs_rgba(WIDTH, HEIGHT, &source, 0, 0)
        .expect("the device passes a neutral VHS through");
    assert_eq!(gpu, source, "a neutral VHS changed the picture");
}

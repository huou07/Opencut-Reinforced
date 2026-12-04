//! Film grain on the device must draw the same bytes as film grain on the CPU.
//!
//! Grain is the one effect here whose arithmetic is almost entirely integer: the cell's
//! value is a wrapping-multiply hash of `(row, column)`, and every one of those
//! operations is exact on a device. The single `f32` step is
//! `channel + grain * strength`, written `mul_add` on the host and `fma` in the shader
//! so both sides perform the same rounded operation.
//!
//! The fixture is deliberately not a smooth gradient: a hash disagreement shows up on a
//! flat region too, but a flat region also makes it obvious WHICH cell disagreed.

mod support;

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 91;
const HEIGHT: u32 = 67;

fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        // Broad bands with fine structure, so both a whole-cell and a per-pixel
        // disagreement would show.
        let base = if (x / 13 + y / 11).is_multiple_of(2) {
            70
        } else {
            180
        };
        let a = if x < 3 {
            255_u8
        } else {
            ((x * 5 + y * 3) % 256) as u8
        };
        pixel[0] = (base + (x % 5) as u8).min(a);
        pixel[1] = (base + (y % 7) as u8).min(a);
        pixel[2] = base.saturating_sub((x % 3) as u8).min(a);
        pixel[3] = a;
    }
    pixels
}

fn expected(amount_basis_points: u16, size_hundredths: u8) -> Vec<u8> {
    process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::Grain {
            amount_basis_points,
            size_hundredths,
        }],
        &[],
    )
    .expect("the CPU pipeline draws grain")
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

/// Fine grain at half strength, which is the product's own preset.
#[test]
fn grain_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(5_000, 2);
    let gpu = device
        .render_grain_rgba(WIDTH, HEIGHT, &picture(), 5_000, 2)
        .expect("the device draws grain");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device grain changed {count} bytes, worst by {worst}"
    );
}

/// Coarse grain, where one hash value covers many pixels — the case where a
/// disagreement about the CELL rather than the pixel shows up.
#[test]
fn coarse_grain_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(8_000, 9);
    let gpu = device
        .render_grain_rgba(WIDTH, HEIGHT, &picture(), 8_000, 9)
        .expect("the device draws grain");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "coarse grain changed {count} bytes, worst by {worst}"
    );
}

/// Full strength on one-pixel cells, where every pixel takes its own hash and the
/// addition is most likely to land on a half.
#[test]
fn full_strength_grain_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(10_000, 1);
    let gpu = device
        .render_grain_rgba(WIDTH, HEIGHT, &picture(), 10_000, 1)
        .expect("the device draws grain");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "full-strength grain changed {count} bytes, worst by {worst}"
    );
}

/// Neutral grain is the identity on both paths.
#[test]
fn a_neutral_grain_changes_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let source = picture();
    let gpu = device
        .render_grain_rgba(WIDTH, HEIGHT, &source, 0, 2)
        .expect("the device passes a neutral grain through");
    assert_eq!(gpu, source, "a neutral grain changed the picture");
}

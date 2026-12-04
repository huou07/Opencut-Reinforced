//! Clarity on the device must draw the same bytes as clarity on the CPU.
//!
//! Clarity is a blur of the picture and then a per-pixel difference against it. The
//! blur half is already proved byte-identical (`gpu_blur_identity`), so this file is
//! about the other half: a LUMINANCE difference, an `f32` multiply, a rounding step
//! and a clamp. That is the part where a device and a host could legitimately
//! disagree, so it is measured rather than argued.
//!
//! Three things make the agreement structural: the average arrives still
//! premultiplied and is divided back out with the host's own integer expression; the
//! rounding is `floor(x + 0.5)` followed by a `0..=255` clamp, where "half up" and
//! Rust's "half away from zero" coincide; and every constant is passed in, never
//! recomputed from a builtin.

mod support;

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 83;
const HEIGHT: u32 = 57;

/// A picture with edges, flat regions and real partial alpha.
///
/// The flat regions matter: clarity's difference is zero there, which is the branch
/// that has to pass through untouched. The partial alpha matters because the average
/// is premultiplied and this is where the division back out could differ.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        let flat = (x / 9 + y / 7).is_multiple_of(2);
        let a = if x < 3 || y < 3 {
            255_u8
        } else {
            ((x * 4 + y * 6) % 256) as u8
        };
        let r = if flat { 40 } else { ((x * 5 + y) % 256) as u8 };
        let g = if flat { 90 } else { ((x + y * 2) % 256) as u8 };
        let b = if flat {
            160
        } else {
            ((x * 3 + y * 7) % 256) as u8
        };
        pixel[0] = r.min(a);
        pixel[1] = g.min(a);
        pixel[2] = b.min(a);
        pixel[3] = a;
    }
    pixels
}

fn expected(radius_milli: u32, amount_basis_points: u16) -> Vec<u8> {
    process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::Clarity {
            amount_basis_points,
            radius_milli,
        }],
        &[],
    )
    .expect("the CPU pipeline draws clarity")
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

/// The product's own clarity: radius 8 at half strength.
#[test]
fn clarity_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(8_000, 5_000);
    let gpu = device
        .render_clarity_rgba(WIDTH, HEIGHT, &picture(), 8, 5_000)
        .expect("the device draws clarity");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device clarity changed {count} bytes, worst by {worst}"
    );
}

/// Full strength, where every edge is pushed to a clamp — the case where a rounding
/// disagreement would be most visible and least forgivable.
#[test]
fn full_strength_clarity_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(4_000, 10_000);
    let gpu = device
        .render_clarity_rgba(WIDTH, HEIGHT, &picture(), 4, 10_000)
        .expect("the device draws clarity");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "full-strength clarity changed {count} bytes, worst by {worst}"
    );
}

/// A radius wider than half the frame, so every average is clamped at the edges and
/// the blur's own rounding is exercised through the contrast pass.
#[test]
fn a_wide_clarity_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(40_000, 3_000);
    let gpu = device
        .render_clarity_rgba(WIDTH, HEIGHT, &picture(), 40, 3_000)
        .expect("the device draws clarity");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a wide clarity changed {count} bytes, worst by {worst}"
    );
}

/// A neutral clarity is the identity on both paths.
#[test]
fn a_neutral_clarity_changes_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let source = picture();
    let cpu = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &source,
        &[EffectReference::Clarity {
            amount_basis_points: 0,
            radius_milli: 8_000,
        }],
        &[],
    )
    .expect("the CPU pipeline passes a neutral clarity through");
    assert_eq!(
        cpu, source,
        "a neutral clarity changed the picture on the CPU"
    );
    let gpu = device
        .render_clarity_rgba(WIDTH, HEIGHT, &source, 8, 0)
        .expect("the device passes a neutral clarity through");
    assert_eq!(
        gpu, source,
        "a neutral clarity changed the picture on the device"
    );
}

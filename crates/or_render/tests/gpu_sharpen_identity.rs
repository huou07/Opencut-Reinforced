//! Sharpen on the device must draw the same bytes as sharpen on the CPU.
//!
//! Sharpen is an unsharp mask: the picture plus a gain times its difference from a
//! blur of itself. The host premultiplies a copy, blurs that, and then masks all four
//! channels — so the device has to reproduce three things in order, and the mask is a
//! fused multiply-add on both sides for the reason the contrast curve records.

mod support;

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 89;
const HEIGHT: u32 = 59;

/// A picture with hard edges — sharpen's whole subject — and real partial alpha, since
/// the host masks against premultiplied colour and clamps colour to alpha afterwards.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        let edge = (x / 6 + y / 5).is_multiple_of(2);
        let a = if x < 4 {
            255_u8
        } else {
            ((x * 6 + y * 2) % 256) as u8
        };
        let r = if edge { 200 } else { 40 };
        let g = if edge { 60 } else { 190 };
        let b = ((x * 3 + y * 5) % 256) as u8;
        pixel[0] = r.min(a);
        pixel[1] = g.min(a);
        pixel[2] = b.min(a);
        pixel[3] = a;
    }
    pixels
}

fn expected(radius_milli: u32, amount_milli: u16) -> Vec<u8> {
    process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::Sharpen {
            amount_milli,
            radius_milli,
        }],
        &[],
    )
    .expect("the CPU pipeline sharpens")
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

/// The product's own sharpen: radius 3 at 60 per cent.
#[test]
fn sharpen_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(3_000, 600);
    let gpu = device
        .render_sharpened_rgba(WIDTH, HEIGHT, &picture(), 3, 600)
        .expect("the device sharpens");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device sharpen changed {count} bytes, worst by {worst}"
    );
}

/// A full-strength mask, where the clamp against alpha does the most work and a
/// fusion difference would be largest.
#[test]
fn full_strength_sharpen_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(4_000, 1_500);
    let gpu = device
        .render_sharpened_rgba(WIDTH, HEIGHT, &picture(), 4, 1_500)
        .expect("the device sharpens");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a full sharpen changed {count} bytes, worst by {worst}"
    );
}

/// A wide radius, so the blur the mask compares against is heavily smoothed.
#[test]
fn a_wide_sharpen_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(30_000, 400);
    let gpu = device
        .render_sharpened_rgba(WIDTH, HEIGHT, &picture(), 30, 400)
        .expect("the device sharpens");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a wide sharpen changed {count} bytes, worst by {worst}"
    );
}

/// Neutral sharpen is the identity on both paths.
#[test]
fn a_neutral_sharpen_changes_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let source = picture();
    let gpu = device
        .render_sharpened_rgba(WIDTH, HEIGHT, &source, 3, 0)
        .expect("the device passes a neutral sharpen through");
    assert_eq!(gpu, source, "a neutral sharpen changed the picture");
}

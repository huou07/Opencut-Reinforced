//! Glow on the device must draw the same bytes as glow on the CPU.
//!
//! Glow is three passes — isolate the bright part, spread it, add it back — and the
//! two ends are `f32`. The threshold divides by `1.0 - threshold`, which is exactly
//! rounded in IEEE-754 on both sides; the luma sum is a multiply-add chain, which is
//! the one thing a backend may contract. That is the assumption this file measures.

mod support;

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 79;
const HEIGHT: u32 = 53;

/// A picture that spans the threshold: dark, midtone and bright regions, plus real
/// partial alpha so the isolate pass's `colour * alpha` is exercised.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        let band = (x / 11 + y / 9) % 3;
        let base: u8 = match band {
            0 => 12,
            1 => 128,
            _ => 240,
        };
        let a = if x < 4 {
            255_u8
        } else {
            ((x * 3 + y * 5) % 256) as u8
        };
        let r = base.saturating_add((x % 7) as u8);
        let g = base.saturating_add((y % 5) as u8);
        let b = base.saturating_sub((x % 3) as u8);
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
        &[EffectReference::Glow {
            radius_milli,
            amount_basis_points,
        }],
        &[],
    )
    .expect("the CPU pipeline draws a glow")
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

/// The product's own glow: radius 8 at 40 per cent.
#[test]
fn a_glow_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(8_000, 4_000);
    let gpu = device
        .render_glow_rgba(WIDTH, HEIGHT, &picture(), 8, 4_000)
        .expect("the device draws a glow");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device glow changed {count} bytes, worst by {worst}"
    );
}

/// Full strength, where the addition clamps at white — the case a rounding
/// disagreement would show in most clearly.
#[test]
fn a_full_glow_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(5_000, 10_000);
    let gpu = device
        .render_glow_rgba(WIDTH, HEIGHT, &picture(), 5, 10_000)
        .expect("the device draws a glow");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a full glow changed {count} bytes, worst by {worst}"
    );
}

/// A radius wider than half the frame, so every spread window is clamped.
#[test]
fn a_wide_glow_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(40_000, 6_000);
    let gpu = device
        .render_glow_rgba(WIDTH, HEIGHT, &picture(), 40, 6_000)
        .expect("the device draws a glow");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a wide glow changed {count} bytes, worst by {worst}"
    );
}

/// A glow whose picture is entirely BELOW the threshold draws nothing, and must draw
/// nothing on both paths — otherwise a device that skipped the isolate would glow a
/// dark frame.
#[test]
fn a_glow_over_a_dark_picture_adds_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let dark: Vec<u8> = (0..(WIDTH * HEIGHT))
        .flat_map(|_| [10_u8, 12, 14, 255])
        .collect();
    let effects = [EffectReference::Glow {
        radius_milli: 6_000,
        amount_basis_points: 5_000,
    }];
    let cpu = process_visual_rgba(WIDTH, HEIGHT, &dark, &effects, &[])
        .expect("the CPU pipeline draws a glow over a dark frame");
    assert_eq!(cpu, dark, "a glow over a dark frame changed it on the CPU");
    let gpu = device
        .render_glow_rgba(WIDTH, HEIGHT, &dark, 6, 5_000)
        .expect("the device draws a glow over a dark frame");
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a glow over a dark frame changed {count} bytes, worst by {worst}"
    );
}

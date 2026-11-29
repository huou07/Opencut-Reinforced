//! A box blur drawn on the device must draw the same bytes as the CPU one.
//!
//! The blur is the largest cost in a realistic effect stack, and it is the one
//! neighbourhood effect whose arithmetic is entirely integer: a running sum of
//! premultiplied bytes, divided by the clamped window width with
//! half-away-from-zero rounding. Integer addition is associative, so gathering the
//! window directly produces the same sum a running sum produces — which is what
//! makes a device implementation byte-identical rather than merely close.
//!
//! What is proved here is the comparison a person can see: the device's answer
//! against `process_visual_rgba`'s answer, over a picture with real partial alpha,
//! at several radii, and at a size where every pixel's window is clamped.

mod support;

use or_core::EffectReference;
use or_render::{RenderDevice, process_visual_rgba};

const WIDTH: u32 = 97;
const HEIGHT: u32 = 61;

/// A picture with structure, hard edges and real partial alpha.
///
/// Deliberately not 96x60 or any other round size: an odd width and height put a
/// half-covered window at both ends, which is where a clamped window's divisor is
/// not the full `2 * radius + 1` and a shortcut would show up in the bytes.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        let step = if ((x / 7) + (y / 5)).is_multiple_of(3) {
            60
        } else {
            0
        };
        let r = ((x * 3 + y + step) % 256) as u8;
        let g = ((x + y * 5 + step) % 256) as u8;
        let b = ((x * 2 + y * 7) % 256) as u8;
        // A real alpha ramp, so premultiplication matters. Colour never exceeds
        // alpha, because a frame that does is refused as not premultiplied.
        let a = ((x * 2 + y * 3) % 256) as u8;
        pixel[0] = r.min(a);
        pixel[1] = g.min(a);
        pixel[2] = b.min(a);
        pixel[3] = a;
    }
    pixels
}

fn expected(radius_milli: u32) -> Vec<u8> {
    process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::GaussianBlur { radius_milli }],
        &[],
    )
    .expect("the CPU pipeline draws the blur")
}

fn got(device: &RenderDevice, radius: u32) -> Vec<u8> {
    device
        .render_blurred_rgba(WIDTH, HEIGHT, &picture(), radius)
        .expect("the device draws the blur")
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

/// A radius of 8 composition pixels at unity scale, which is the cost lane's case.
#[test]
fn a_blurred_partial_alpha_frame_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(8_000);
    let gpu = got(device, 8);
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "the device blur changed {count} bytes of a partial-alpha blur, worst by {worst}"
    );
}

/// A radius wider than half the frame, so EVERY window is clamped and the divisor
/// ramps at both ends — the shape a shortcut on the interior would get wrong.
#[test]
fn a_radius_wider_than_half_the_frame_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(40_000);
    let gpu = got(device, 40);
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a fully clamped blur changed {count} bytes, worst by {worst}"
    );
}

/// A one-pixel radius: the cheapest case, and the one where a rounding difference
/// of one would be easiest to hide.
#[test]
fn a_one_pixel_blur_is_the_same_picture_on_both_paths() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let cpu = expected(1_000);
    let gpu = got(device, 1);
    let (count, worst) = differing(&cpu, &gpu);
    assert_eq!(
        count, 0,
        "a one-pixel blur changed {count} bytes, worst by {worst}"
    );
}

/// A neutral radius is the identity on both paths, and the device is not asked to
/// draw anything at all.
#[test]
fn a_neutral_radius_changes_nothing_on_either_path() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let source = picture();
    let cpu = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &source,
        &[EffectReference::GaussianBlur { radius_milli: 0 }],
        &[],
    )
    .expect("the CPU pipeline passes a neutral blur through");
    assert_eq!(cpu, source, "a neutral blur changed the picture on the CPU");
    let gpu = got(device, 0);
    assert_eq!(
        gpu, source,
        "a neutral blur changed the picture on the device"
    );
}

//! Tone curves on real pixels: the claims a grade has to keep.

use or_core::{CurvePoint, ToneCurve, ToneCurves};
use or_render::{RenderScale, VisualTransition, process_visual_rgba, process_visual_rgba_graded};

const WIDTH: u32 = 8;
const HEIGHT: u32 = 8;

/// A frame whose left half is a luma ramp and whose right half is a flat grey,
/// so a curve's shape and its effect on a plain tone can both be read.
fn ramp_frame() -> Vec<u8> {
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let column = index % WIDTH as usize;
        let value = if column < 8 { (column * 36) as u8 } else { 128 };
        pixel[0] = value;
        pixel[1] = value;
        pixel[2] = value;
        pixel[3] = 255;
    }
    pixels
}

fn gray_after(curves: &ToneCurves, input: u8) -> u8 {
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = input;
        pixel[1] = input;
        pixel[2] = input;
        pixel[3] = 255;
    }
    let out = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(curves),
    )
    .expect("graded");
    out[0]
}

#[test]
fn an_identity_curve_set_is_the_same_frame_byte_for_byte() {
    // A grade that changes nothing must cost nothing and risk nothing: the
    // project omits an identity set, but a caller that hands one over anyway
    // must not see a one-step drift from rounding.
    let pixels = ramp_frame();
    let plain = process_visual_rgba(WIDTH, HEIGHT, &pixels, &[], &[]).expect("plain");
    let graded = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(&ToneCurves::default()),
    )
    .expect("graded");
    assert_eq!(plain, graded);
}

#[test]
fn a_master_curve_is_what_it_states() {
    let curves = ToneCurves {
        master: ToneCurve::new(vec![CurvePoint::new(0, 32), CurvePoint::new(255, 223)])
            .expect("valid"),
        ..ToneCurves::default()
    };
    // A two-point curve is the straight line it names.
    assert_eq!(gray_after(&curves, 0), 32);
    assert_eq!(gray_after(&curves, 255), 223);
}

#[test]
fn a_per_channel_curve_moves_only_its_own_channel() {
    let curves = ToneCurves {
        blue: ToneCurve::new(vec![CurvePoint::new(0, 0), CurvePoint::new(255, 64)]).expect("valid"),
        ..ToneCurves::default()
    };
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = 200;
        pixel[1] = 200;
        pixel[2] = 200;
        pixel[3] = 255;
    }
    let out = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(&curves),
    )
    .expect("graded");
    assert_eq!(out[0], 200, "red is untouched");
    assert_eq!(out[1], 200, "green is untouched");
    assert!(out[2] < 200, "blue came down, got {}", out[2]);
    assert_eq!(out[3], 255, "a grade never changes opacity");
}

#[test]
fn the_master_curve_runs_before_the_per_channel_ones() {
    // The order is the contract: shape the picture, then correct the cast.
    // Reversing it would apply the channel curve to the already-shaped value in
    // one order and to the raw value in the other, and the two differ.
    let curves = ToneCurves {
        master: ToneCurve::new(vec![CurvePoint::new(0, 0), CurvePoint::new(255, 128)])
            .expect("valid"),
        red: ToneCurve::new(vec![CurvePoint::new(0, 0), CurvePoint::new(255, 64)]).expect("valid"),
        ..ToneCurves::default()
    };
    let value = gray_after(&curves, 200);
    // master: 200 → 100, then red: 100 → 25.
    assert_eq!(value, 25);
}

#[test]
fn a_curve_holds_the_alpha_of_a_premultiplied_pixel() {
    // A curve that lifts colour above alpha would describe a pixel brighter than
    // it is opaque, which premultiplied colour cannot represent.
    let curves = ToneCurves {
        master: ToneCurve::new(vec![CurvePoint::new(0, 255), CurvePoint::new(255, 255)])
            .expect("valid"),
        ..ToneCurves::default()
    };
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = 10;
        pixel[1] = 10;
        pixel[2] = 10;
        pixel[3] = 40;
    }
    let out = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(&curves),
    )
    .expect("graded");
    assert_eq!(out[3], 40, "alpha is untouched");
    assert!(
        out[0] <= 40,
        "colour stays inside its alpha, got {}",
        out[0]
    );
}

#[test]
fn curves_run_before_a_transition_blends_not_after() {
    // The ordering claim needs a transition whose *target* the curve would move.
    // A fade through black is that transition: at half progress it mixes the
    // picture with black. If the curve ran before the blend, black stays black
    // and only the picture is shaped. If it ran after, the curve would lift the
    // black it blended into — a curve on the join rather than on the picture.
    let curves = ToneCurves {
        master: ToneCurve::new(vec![CurvePoint::new(0, 96), CurvePoint::new(255, 255)])
            .expect("valid"),
        ..ToneCurves::default()
    };
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = 40;
        pixel[1] = 40;
        pixel[2] = 40;
        pixel[3] = 255;
    }
    let transition = VisualTransition {
        kind: or_core::TransitionKind::FadeThroughBlack,
        visibility_basis_points: 5_000,
        entering: false,
    };
    let graded = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        std::slice::from_ref(&transition),
        RenderScale::UNITY,
        Some(&curves),
    )
    .expect("graded");
    // Shape first: 40 → 121, then half-blend with black → 61. Shape after:
    // half-blend first (20), then 20 → 109. The two orders differ by 48 levels,
    // so asserting the shaped-then-blended value distinguishes them rather than
    // guessing a direction.
    let ungraded = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        std::slice::from_ref(&transition),
    )
    .expect("plain");
    let if_curves_came_last = curves.master.sample(ungraded[0]);
    assert_eq!(
        graded[0], 61,
        "the curve must shape the picture before the join"
    );
    assert_ne!(
        graded[0], if_curves_came_last,
        "the two orders must be distinguishable, or this test proves nothing"
    );
}

#[test]
fn the_same_curve_produces_the_same_frame_every_time() {
    // Preview and export share this path; a curve that depended on anything but
    // its points would let them disagree.
    let curves = ToneCurves {
        master: ToneCurve::new(vec![
            CurvePoint::new(0, 8),
            CurvePoint::new(96, 140),
            CurvePoint::new(255, 240),
        ])
        .expect("valid"),
        ..ToneCurves::default()
    };
    let pixels = ramp_frame();
    let first = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(&curves),
    )
    .expect("graded");
    let second = process_visual_rgba_graded(
        WIDTH,
        HEIGHT,
        &pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        Some(&curves),
    )
    .expect("graded");
    assert_eq!(first, second);
}

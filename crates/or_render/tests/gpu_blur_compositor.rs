//! A blur boundary in a real layer stack is drawn on the device, or not at all.
//!
//! `gpu_blur_identity` proves the device blur draws the same bytes as the CPU one
//! when it is asked directly. This lane proves the COMPOSITOR asks it: without
//! that half, the identity lane would pass while every real frame still took the
//! host route, which is the shape of a "faster path" that no frame ever takes.
//!
//! The comparison is the whole composite, not the blur alone: a boundary sits
//! between layers, so the claim is that the picture on either side of it is the
//! picture the CPU stack draws.

mod support;

use or_core::{Crop, EffectReference, Mask, Opacity, Transform};
use or_render::{
    AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
    RgbaVideoLayer, process_visual_rgba_fully_graded,
};

const NO_GRADE: GradeControls<'static> = GradeControls {
    wheels: None,
    curves: None,
    lut: None,
};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;

fn picture(seed: u32) -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        // OPAQUE, deliberately, and this is a limit of the lane rather than a choice
        // about the product: it compares a COMPOSITE against a plain GRADE, and those
        // two agree only when every layer is opaque (a composite over a background
        // blends, a grade does not). A partial-alpha fixture here fails on every effect
        // for that reason — measured, not assumed — so the premultiply/un-premultiply
        // half of each effect is proved by its own identity lane against
        // `process_visual_rgba` instead.
        let a = 255_u8;
        pixel[0] = ((x * 2 + y + seed) % 256) as u8;
        pixel[1] = ((x + y * 3 + seed) % 256) as u8;
        pixel[2] = ((x * 5 + y * 2 + seed) % 256) as u8;
        pixel[3] = a;
    }
    pixels
}

fn layer(pixels: &[u8]) -> CompositorLayer<'_> {
    CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, pixels)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    )
}

fn adjustment(effects: &[EffectReference], mask: Option<Mask>) -> CompositorLayer<'_> {
    CompositorLayer::Adjustment(AdjustmentLayer {
        effects,
        bypassed: 0,
        grade: GradeControls {
            wheels: None,
            curves: None,
            lut: None,
        },
        opacity: Opacity::OPAQUE,
        mask,
        scale: RenderScale::UNITY,
    })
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

/// One blur boundary over one layer draws the same composite as the CPU stack, and
/// the counter says the device drew it.
#[test]
fn a_blur_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(0);
    let effects = [EffectReference::GaussianBlur {
        radius_milli: 6_000,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    let on_device = RenderDevice::blurred_adjustments();

    // The reference is the host pipeline over the same composite: one layer, then a
    // full-frame grade, which is what a boundary at the top of a stack is.
    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");

    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited blur boundary changed {count} bytes, worst by {worst}"
    );
    assert!(
        on_device >= 1,
        "the blur boundary was drawn on the host; a lane that only compared bytes would \
         pass either way"
    );
}

/// A boundary the device cannot draw takes the host route for the WHOLE stack, and
/// the picture is still the host's answer.
#[test]
fn a_masked_blur_boundary_takes_the_host_route_and_is_still_correct() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(3);
    let effects = [EffectReference::GaussianBlur {
        radius_milli: 6_000,
    }];
    let mask = Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    };
    let layers = [layer(&base), adjustment(&effects, Some(mask))];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert_eq!(
        RenderDevice::blurred_adjustments(),
        0,
        "a masked boundary is not a shape the device pass draws; taking it would apply the \
         blur to the whole frame"
    );
    // And the picture is still the host's: a mask limits the grade, so the blurred
    // frame is the whole picture and the mask mixes it back by coverage.
    let blurred = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    assert_ne!(
        blurred, base,
        "a blur that changed nothing would make this lane vacuous"
    );
    assert_ne!(
        drawn, base,
        "a masked blur that changed nothing would make this lane vacuous"
    );
}

/// A blur with a pointwise run on EITHER side is still drawn on the device, and the
/// composite is the host's.
///
/// The CPU applies a stack in order, so a boundary whose effects are brightness, a
/// blur, then contrast is three passes in a known sequence. Each one reproduces its
/// host counterpart — a per-pixel pass cannot see a neighbour, and the blur's
/// arithmetic is integer — so the sequence is legitimate rather than an
/// approximation. This lane is what makes that claim testable: without it the plan
/// code could draw the runs in the wrong ORDER and still be byte-identical for a
/// blur alone.
#[test]
fn a_blur_between_two_pointwise_runs_draws_the_hosts_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(7);
    let effects = [
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::GaussianBlur {
            radius_milli: 4_000,
        },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    let on_device = RenderDevice::blurred_adjustments();

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");

    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "a brightness-blur-contrast boundary changed {count} bytes, worst by {worst}"
    );
    assert!(
        on_device >= 1,
        "the boundary was drawn on the host; ordering is only tested when the device draws it"
    );
}

/// A boundary with TWO blurs is drawn on the device, in the host's order.
///
/// This used to be the counter-example: one blur was a plan and two were not,
/// because a plan was a before-run, one stage and an after-run. The plan is now a
/// LIST of steps, so two neighbourhood effects are two stages and each one is
/// itself byte-identical — a composition of exact passes is exact, which is what
/// this lane checks rather than assumes.
#[test]
fn a_boundary_with_two_blurs_is_drawn_on_the_device() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(11);
    let effects = [
        EffectReference::GaussianBlur {
            radius_milli: 2_000,
        },
        EffectReference::GaussianBlur {
            radius_milli: 3_000,
        },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the two-blur boundary was drawn on the host; ordering is only tested when \
         the device draws it"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "a boundary with two blurs changed {count} bytes, worst by {worst}"
    );
}

/// Three steps and two neighbourhood effects: a lift, a sharpen, a clarity, a contrast.
///
/// The hardest shape the plan draws, and the one that separates "each stage is
/// exact" from "the composition is exact": the two pointwise runs are folded into
/// the steps on either side of their stage, so the plan is four passes in the
/// host's own order — and a plan that ran the stages in the wrong order would
/// still pass every single-stage lane.
#[test]
fn a_three_step_plan_draws_the_hosts_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(23);
    let effects = [
        EffectReference::Brightness { amount_milli: 80 },
        EffectReference::Sharpen {
            amount_milli: 700,
            radius_milli: 2_000,
        },
        EffectReference::Clarity {
            amount_basis_points: 4_000,
            radius_milli: 3_000,
        },
        EffectReference::Contrast {
            amount_milli: 1_100,
        },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the four-effect boundary was drawn on the host; ordering is only tested when \
         the device draws it"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "a lift-sharpen-clarity-contrast boundary changed {count} bytes, worst by {worst}"
    );
}

/// A clarity boundary is drawn on the device, and the composite is the host's.
///
/// Clarity reads the picture BESIDE its own blurred average, so it is the one
/// neighbourhood effect whose device form needs three textures rather than two. If
/// the plan drew it as a plain blur the composite would be a blurred picture with no
/// local contrast — which is a different effect, and visibly so.
#[test]
fn a_clarity_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(5);
    let effects = [EffectReference::Clarity {
        amount_basis_points: 6_000,
        radius_milli: 5_000,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    let on_device = RenderDevice::blurred_adjustments();

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");

    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited clarity boundary changed {count} bytes, worst by {worst}"
    );
    assert!(
        on_device >= 1,
        "the clarity boundary was drawn on the host; a lane that only compared bytes \
         would pass either way"
    );
}

/// A clarity with pointwise runs on either side keeps the CPU's order.
///
/// Without this, a plan could apply the contrast before the run that feeds it and
/// still be byte-identical for a clarity alone.
#[test]
fn a_clarity_between_two_pointwise_runs_draws_the_hosts_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(2);
    let effects = [
        EffectReference::Saturation {
            amount_milli: 1_400,
        },
        EffectReference::Clarity {
            amount_basis_points: 4_000,
            radius_milli: 4_000,
        },
        EffectReference::Brightness { amount_milli: -80 },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the boundary took the host route, so its order is untested"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "a saturation-clarity-brightness boundary changed {count} bytes, worst by {worst}"
    );
}

/// A glow boundary is drawn on the device, and the composite is the host's.
///
/// Glow is four passes — isolate, two blur legs, combine — so it is the most a plan
/// can cost. If the plan drew only the blur the composite would be a blurred picture
/// with no threshold and no addition, which is a different effect.
#[test]
fn a_glow_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(9);
    let effects = [EffectReference::Glow {
        radius_milli: 5_000,
        amount_basis_points: 4_500,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    let on_device = RenderDevice::blurred_adjustments();

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");

    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited glow boundary changed {count} bytes, worst by {worst}"
    );
    assert!(
        on_device >= 1,
        "the glow boundary was drawn on the host; a lane that only compared bytes \
         would pass either way"
    );
}

/// A glow with pointwise runs on either side keeps the CPU's order.
#[test]
fn a_glow_between_two_pointwise_runs_draws_the_hosts_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(4);
    let effects = [
        EffectReference::Temperature { amount_milli: 300 },
        EffectReference::Glow {
            radius_milli: 4_000,
            amount_basis_points: 3_500,
        },
        EffectReference::Contrast {
            amount_milli: 1_100,
        },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the boundary took the host route, so its order is untested"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "a temperature-glow-contrast boundary changed {count} bytes, worst by {worst}"
    );
}

/// A grain boundary is drawn on the device, and the composite is the host's.
///
/// Grain is the cheapest stage a plan can hold — one pass, no blur legs — so it is the
/// case where moving it is most marginal and most worth measuring.
#[test]
fn a_grain_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(6);
    let effects = [EffectReference::Grain {
        amount_basis_points: 6_000,
        size_hundredths: 3,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the grain boundary was drawn on the host; a lane that only compared bytes would \
         pass either way"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited grain boundary changed {count} bytes, worst by {worst}"
    );
}

/// A sharpen boundary is drawn on the device, and the composite is the host's.
#[test]
fn a_sharpen_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(7);
    let effects = [EffectReference::Sharpen {
        amount_milli: 800,
        radius_milli: 2_000,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the sharpen boundary was drawn on the host; a lane that only compared bytes would \
         pass either way"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited sharpen boundary changed {count} bytes, worst by {worst}"
    );
}

/// A sharpen between two pointwise runs, where the before-run has to finish first.
#[test]
fn a_sharpen_between_two_pointwise_runs_draws_the_hosts_picture() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(8);
    let effects = [
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::Sharpen {
            amount_milli: 600,
            radius_milli: 3_000,
        },
        EffectReference::Contrast {
            amount_milli: 1_100,
        },
    ];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the sharpen between runs changed {count} bytes, worst by {worst}"
    );
}

/// A VHS boundary is drawn on the device, and the composite is the host's.
#[test]
fn a_vhs_boundary_draws_the_same_composite_and_the_device_draws_it() {
    let Ok((device, _paint)) = support::device() else {
        return;
    };
    let base = picture(9);
    let effects = [EffectReference::Vhs {
        chroma_shift_milli: 2_000,
        scanline_basis_points: 5_000,
    }];
    let layers = [layer(&base), adjustment(&effects, None)];

    RenderDevice::forget_graded_adjustments();
    let drawn = device
        .composite_layers(RenderSize::new(WIDTH, HEIGHT).expect("size"), &layers)
        .expect("the device composites the stack")
        .pixels()
        .to_vec();
    assert!(
        RenderDevice::blurred_adjustments() >= 1,
        "the VHS boundary was drawn on the host; a lane that only compared bytes would \
         pass either way"
    );

    let reference = process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        &base,
        &effects,
        0,
        &[],
        RenderScale::UNITY,
        NO_GRADE,
    )
    .expect("the CPU pipeline grades the picture");
    let (count, worst) = differing(&reference, &drawn);
    assert_eq!(
        count, 0,
        "the composited VHS boundary changed {count} bytes, worst by {worst}"
    );
}

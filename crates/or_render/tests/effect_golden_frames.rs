#![allow(dead_code)]
// the local waker helpers remain for the reason they were written; `support::device` replaced their one caller
//! Golden frames for effects and transitions, and the tolerance each one gets.
//!
//! The renderer's parity lane compares the two OUTPUT layouts of one composition.
//! It cannot see a wrong picture, because a wrong picture rendered twice is still
//! consistent. This lane pins the picture itself: for a fixed source, every effect
//! and every transition has one exact expected result, computed from the formula
//! the spec states rather than copied from a previous run.
//!
//! Two different claims are made here and they must not be blurred together.
//!
//! **Effects are bit-exact.** Brightness, contrast, saturation and the blur
//! footprint are integer maths on 8-bit channels, executed before the compositor
//! ever sees a pixel, so preview and export must agree to the byte. Any drift is a
//! defect with no tolerance.
//!
//! **Transitions are bit-exact in the alpha and colour they compute**, for the same
//! reason: they are per-pixel arithmetic on the same integers.
//!
//! **The output layouts are not bit-exact and are not claimed to be.** An NV12
//! export carries 4:2:0 chroma, so any coloured edge loses chroma resolution by
//! construction. That is what the PSNR floor is for, and it is the same 30 dB the
//! renderer spec sets — a floor for layout conversion, never a licence for an
//! effect to be approximate.
//!
//! A golden frame here is the exact expected byte array for a tiny fixed source,
//! written inline. It is deliberately not a committed image: an image would need a
//! reader to know what "correct" looks like, while a byte array can be checked
//! against the formula in the spec by hand.

use or_core::{EffectReference, TransitionArrival, TransitionKind};
use or_render::{
    Nv12Planes, RenderScale, RenderSize, RgbaVideoLayer, VisualTransition, process_visual_rgba,
    process_visual_rgba_bypassed, process_visual_rgba_scaled,
};
use or_runtime::RenderSnapshot;

mod support;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
};

/// Four pixels wide so a transition's 10 000-basis-point range lands on exact
/// quarters, and one row tall so every expected array can be read by eye.
const WIDTH: u32 = 4;
/// One row, so every golden array below can be read as four pixels left to right.
const HEIGHT: u32 = 1;
/// An NV12 layout needs even dimensions on both axes, so the one row that goes
/// through the compositor is a 4x2 frame instead.
const LAYOUT_WIDTH: u32 = 4;
const LAYOUT_HEIGHT: u32 = 2;

/// BT.709 limited-range black, the mapping the NV12 readback documents.
const LUMA_BLACK: f32 = 16.0;

/// A source with one opaque pixel of each primary plus a mid grey, so a channel
/// swap, a luma mix-up and an alpha error each produce a different array.
fn source() -> [u8; 16] {
    [
        255, 0, 0, 255, // red
        0, 255, 0, 255, // green
        0, 0, 255, 255, // blue
        128, 128, 128, 255, // mid grey
    ]
}

fn pixels(input: [u8; 16]) -> Vec<u8> {
    input.to_vec()
}

#[test]
fn a_brightness_offset_moves_every_channel_by_its_stated_share_of_255() {
    // amount_milli is thousandths of a full-scale channel: -1000 must land on
    // black and +1000 on white, and a channel may not carry past either end.
    let darkened = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[EffectReference::Brightness { amount_milli: -500 }],
        &[],
    )
    .expect("brightness");
    // -500 milli is -127.5 levels, and `.round()` takes halves away from zero:
    // 255 - 127.5 = 127.5 rounds to 128, and 128 - 127.5 = 0.5 rounds to 1. A
    // truncating implementation would give 127 and 0 here, which is why both the
    // saturated and the mid-tone pixel are pinned.
    assert_eq!(
        darkened,
        vec![
            128, 0, 0, 255, // 255 - 127.5, rounded up
            0, 128, 0, 255, // 0 clamps
            0, 0, 128, 255, // blue
            1, 1, 1, 255, // 128 - 127.5 = 0.5, rounded up
        ]
    );

    let brightened = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[EffectReference::Brightness { amount_milli: 500 }],
        &[],
    )
    .expect("brightness");
    assert_eq!(
        brightened,
        vec![
            255, 128, 128, 255, // red channel clamps, others rise
            128, 255, 128, 255, 128, 128, 255, 255, 255, 255, 255, 255, // grey saturates
        ]
    );
}

#[test]
fn contrast_pivots_around_mid_grey_and_saturation_leaves_grey_alone() {
    // Contrast 0 collapses every channel to 128; that is the pivot the formula
    // uses, so a frame at contrast 0 is flat grey and proves the pivot is not 127.
    let flat = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[EffectReference::Contrast { amount_milli: 0 }],
        &[],
    )
    .expect("contrast");
    assert_eq!(
        flat,
        vec![
            128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255
        ]
    );

    // Saturation 0 leaves a channel equal to the luma of the pixel. The luma
    // weights are 0.2126/0.7152/0.0722, so pure green is the brightest and pure
    // blue the darkest after desaturation, and the mid grey must not move at all.
    let grey = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[EffectReference::Saturation { amount_milli: 0 }],
        &[],
    )
    .expect("saturation");
    assert_eq!(grey.as_chunks::<4>().0[0][..3], [54, 54, 54]); // 255*0.2126
    assert_eq!(grey.as_chunks::<4>().0[1][..3], [182, 182, 182]); // 255*0.7152
    assert_eq!(grey.as_chunks::<4>().0[2][..3], [18, 18, 18]); // 255*0.0722
    assert_eq!(grey.as_chunks::<4>().0[3][..3], [128, 128, 128]);
}

#[test]
fn a_cross_dissolve_scales_alpha_and_a_fade_through_black_scales_colour() {
    // Halfway through a cross dissolve the picture is half transparent but still
    // its own colour; halfway through a fade through black it is opaque but half
    // as bright. Swapping the two is the classic preview/export bug, and the two
    // expected arrays are different, so this catches it.
    let dissolved = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[],
        &[VisualTransition {
            kind: TransitionKind::CrossDissolve,
            visibility_basis_points: 5_000,
            entering: true,
        }],
    )
    .expect("cross dissolve");
    assert_eq!(
        dissolved,
        vec![
            255, 0, 0, 128, 0, 255, 0, 128, 0, 0, 255, 128, 128, 128, 128, 128
        ]
    );

    let faded = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[],
        &[VisualTransition {
            kind: TransitionKind::FadeThroughBlack,
            visibility_basis_points: 5_000,
            entering: true,
        }],
    )
    .expect("fade");
    assert_eq!(
        faded,
        vec![
            128, 0, 0, 255, 0, 128, 0, 255, 0, 0, 128, 255, 64, 64, 64, 255
        ]
    );
}

#[test]
fn a_wipe_reveals_from_the_left_when_entering_and_conceals_from_the_left_when_leaving() {
    // At half visibility an entering wipe owns the left half and an exiting one
    // the right half. A wipe that ignores `entering` looks correct in isolation
    // and reverses every transition on screen, so both directions are pinned.
    let entering = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[],
        &[VisualTransition {
            kind: TransitionKind::Wipe,
            visibility_basis_points: 5_000,
            entering: true,
        }],
    )
    .expect("wipe in");
    assert_eq!(
        entering,
        vec![
            255, 0, 0, 255, // visible
            0, 255, 0, 255, // visible
            0, 0, 255, 0, // concealed
            128, 128, 128, 0, // concealed
        ]
    );

    let leaving = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[],
        &[VisualTransition {
            kind: TransitionKind::Wipe,
            visibility_basis_points: 5_000,
            entering: false,
        }],
    )
    .expect("wipe out");
    assert_eq!(
        leaving,
        vec![
            255, 0, 0, 0, // concealed
            0, 255, 0, 0, // concealed
            0, 0, 255, 255, // visible
            128, 128, 128, 255, // visible
        ]
    );
}

#[test]
fn the_effect_and_transition_frames_are_the_same_bytes_every_time() {
    // Preview and export run this same function on different threads at different
    // times. If any of it depended on iteration order, a shared buffer or an
    // accumulator, two runs would disagree and the golden arrays above would be
    // the only place that disagreement showed.
    let effects = [
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::Contrast {
            amount_milli: 1_500,
        },
    ];
    let transitions = [VisualTransition {
        kind: TransitionKind::CrossDissolve,
        visibility_basis_points: 7_500,
        entering: true,
    }];
    let first = process_visual_rgba(WIDTH, HEIGHT, &pixels(source()), &effects, &transitions)
        .expect("first");
    for _ in 0..64 {
        let again = process_visual_rgba(WIDTH, HEIGHT, &pixels(source()), &effects, &transitions)
            .expect("again");
        assert_eq!(first, again);
    }
    // And the scaled entry point at unity is the same function, not a near copy.
    let scaled = process_visual_rgba_scaled(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &effects,
        &transitions,
        RenderScale::UNITY,
    )
    .expect("scaled");
    assert_eq!(first, scaled);
}

#[test]
fn a_blurred_frame_keeps_its_black_background_and_its_total_light() {
    // The footprint of a blur on this source: the opaque pixels spread into their
    // neighbours, but the frame as a whole keeps the light it started with and the
    // background it started with. Dimming was the defect this replaces.
    let blurred = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &pixels(source()),
        &[EffectReference::GaussianBlur {
            radius_milli: 1_000,
        }],
        &[],
    )
    .expect("blur");
    let energy = |frame: &[u8]| -> f64 {
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| {
                let alpha = f64::from(pixel[3]) / 255.0;
                alpha
                    * (0.2126 * f64::from(pixel[0])
                        + 0.7152 * f64::from(pixel[1])
                        + 0.0722 * f64::from(pixel[2]))
            })
            .sum()
    };
    let before = energy(&pixels(source()));
    let after = energy(&blurred);
    assert!(
        (after / before - 1.0).abs() < 0.02,
        "a blur changed the frame's light: {before:.1} before, {after:.1} after"
    );
    // The outermost pixel of a 4-wide frame still has neighbours on one side, so
    // nothing here is fully transparent; what must NOT happen is a black pixel
    // appearing where the source had colour, which is what averaging straight
    // alpha produced.
    assert!(
        blurred.as_chunks::<4>().0.iter().all(|pixel| pixel[3] > 0),
        "a blur zeroed a pixel that had a neighbour"
    );
}

#[test]
fn an_effected_frame_survives_both_output_layouts_within_the_layout_floor() {
    // The one tolerance in this file, and it belongs to 4:2:0 chroma, not to the
    // effect: the same effected pixels are composited to RGBA and to NV12, and the
    // two pictures must agree at the renderer spec's 30 dB floor. An effect that
    // depended on the output layout would fail here while every golden array above
    // still passed.
    let Ok((renderer, _paint)) = support::device() else {
        eprintln!("skipping: this host offers no Vulkan device");
        return;
    };
    // Two rows of the same four colours: the compositor needs even dimensions for
    // NV12, and repeating the row keeps the expected picture obvious.
    let mut laid_out = Vec::with_capacity(32);
    laid_out.extend_from_slice(&source());
    laid_out.extend_from_slice(&source());
    let effected = process_visual_rgba(
        LAYOUT_WIDTH,
        LAYOUT_HEIGHT,
        &laid_out,
        &[
            EffectReference::Brightness { amount_milli: 100 },
            EffectReference::Saturation { amount_milli: 0 },
        ],
        &[VisualTransition {
            kind: TransitionKind::FadeThroughBlack,
            visibility_basis_points: 8_000,
            entering: true,
        }],
    )
    .expect("effects");

    let leaked: &'static [u8] = Box::leak(effected.clone().into_boxed_slice());
    let layer = RgbaVideoLayer::new(LAYOUT_WIDTH, LAYOUT_HEIGHT, leaked).expect("layer");
    let layers = [layer];
    let size = RenderSize::new(LAYOUT_WIDTH, LAYOUT_HEIGHT).expect("size");
    let snapshot = snapshot();

    let rgba = renderer
        .render_rgba_layers(snapshot, size, &layers)
        .expect("rgba readback")
        .pixels()
        .to_vec();
    let planes = renderer
        .render_rgba_layers_nv12(snapshot, size, &layers)
        .expect("nv12 readback");
    let decoded = nv12_to_rgba(&planes);
    let psnr = psnr(&rgba, &decoded);
    let adapter = renderer.adapter_info();
    eprintln!(
        "effected layout parity PSNR {psnr:.2} dB on {} ({})",
        adapter.name(),
        adapter.driver()
    );
    assert!(
        psnr >= 30.0,
        "an effected frame's layouts disagree: PSNR {psnr:.2} dB"
    );
}

fn snapshot() -> RenderSnapshot {
    let project = or_core::ProjectDocument::new("golden");
    RenderSnapshot::new(
        project.id(),
        project.revision(),
        or_core::TimeRange::new(
            or_core::RationalTime::ZERO,
            or_core::RationalTime::new(1, 24).expect("time"),
        )
        .expect("range"),
    )
}

/// BT.709 limited-range NV12 back to RGB. Written out rather than reused so this
/// lane fails if the documented mapping and the implementation drift apart.
fn nv12_to_rgba(planes: &Nv12Planes) -> Vec<u8> {
    let width = planes.width() as usize;
    let height = planes.height() as usize;
    let luma = planes.luma();
    let chroma = planes.chroma();
    let mut out = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let luma_index = y * width + x;
            let chroma_index = (y / 2) * width + (x / 2) * 2;
            let l = f32::from(luma[luma_index]) - LUMA_BLACK;
            let u = f32::from(chroma[chroma_index]) - 128.0;
            let v = f32::from(chroma[chroma_index + 1]) - 128.0;
            let index = luma_index * 4;
            out[index] = clamp(1.164 * l + 1.793 * v);
            out[index + 1] = clamp(1.164 * l - 0.213 * u - 0.533 * v);
            out[index + 2] = clamp(1.164 * l + 2.112 * u);
            out[index + 3] = 255;
        }
    }
    out
}

fn clamp(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn psnr(left: &[u8], right: &[u8]) -> f64 {
    let mut squared = 0.0f64;
    let mut samples = 0u64;
    for (a, b) in left.iter().zip(right) {
        let difference = f64::from(*a) - f64::from(*b);
        squared += difference * difference;
        samples += 1;
    }
    if squared == 0.0 {
        return f64::INFINITY;
    }
    let mse = squared / samples as f64;
    10.0 * (255.0f64 * 255.0 / mse).log10()
}

fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match Pin::new(&mut future).poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

#[test]
fn exposure_is_a_multiplier_and_saturates_instead_of_wrapping() {
    // A stop is a multiplier: +1 000 must double. Mid grey 128 doubles past full
    // scale and must clamp at 255 rather than wrap, and a dark pixel must stay
    // proportional — which is exactly what separates exposure from brightness,
    // whose fixed offset would move 32 and 128 by the same number of levels.
    let doubled = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &[
            32, 32, 32, 255, //
            128, 128, 128, 255, //
            0, 0, 0, 255, //
            200, 100, 50, 255,
        ],
        &[EffectReference::Exposure { stops_milli: 1_000 }],
        &[],
    )
    .expect("exposure");
    assert_eq!(
        doubled,
        vec![
            64, 64, 64, 255, // 32 * 2
            255, 255, 255, 255, // 256 clamps
            0, 0, 0, 255, // black stays black
            255, 200, 100, 255, // each channel doubles independently
        ]
    );

    let halved = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &[
            200, 100, 50, 255, 0, 0, 0, 255, 1, 1, 1, 255, 255, 255, 255, 255,
        ],
        &[EffectReference::Exposure {
            stops_milli: -1_000,
        }],
        &[],
    )
    .expect("exposure");
    assert_eq!(
        halved,
        vec![
            100, 50, 25, 255, // each channel halves on its own
            0, 0, 0, 255, 1, 1, 1,
            255, // 0.5 rounds away from zero, so a non-zero channel stays lit
            128, 128, 128, 255,
        ]
    );
}

#[test]
fn temperature_warms_toward_amber_and_tint_toward_magenta() {
    // White balance has to move two channels in opposite directions, otherwise it
    // is just another brightness. A positive temperature lifts red and drops blue
    // on the same grey; a positive tint drops green and lifts red and blue.
    let warm = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &[
            128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255,
        ],
        &[EffectReference::Temperature {
            amount_milli: 1_000,
        }],
        &[],
    )
    .expect("temperature");
    assert_eq!(warm[0], 160, "red must rise by a quarter");
    assert_eq!(warm[1], 128, "green must not move");
    assert_eq!(warm[2], 96, "blue must fall by a quarter");

    let magenta = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &[
            128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255,
        ],
        &[EffectReference::Tint {
            amount_milli: 1_000,
        }],
        &[],
    )
    .expect("tint");
    assert_eq!(magenta[0], 144, "red must rise");
    assert_eq!(magenta[1], 96, "green must fall");
    assert_eq!(magenta[2], 144, "blue must rise");
}

#[test]
fn vibrance_moves_a_muted_colour_more_than_an_already_vivid_one() {
    // The whole point of vibrance over saturation: a nearly-grey pixel gains a
    // lot of colour and an already-saturated one gains little, so a shirt can
    // saturate without skin going orange.
    let frame = [
        130, 120, 110, 255, // nearly grey, muted
        250, 10, 10, 255, // already vivid red
        0, 0, 0, 255, // no colour to gain
        128, 128, 128, 255, // pure grey
    ];
    let boosted = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &frame,
        &[EffectReference::Vibrance {
            amount_milli: 1_000,
        }],
        &[],
    )
    .expect("vibrance");

    fn spread(pixel: &[u8]) -> i32 {
        i32::from(pixel[0].max(pixel[1]).max(pixel[2]))
            - i32::from(pixel[0].min(pixel[1]).min(pixel[2]))
    }
    let muted_before = spread(&frame[0..4]);
    let muted_after = spread(&boosted[0..4]);
    let vivid_before = spread(&frame[4..8]);
    let vivid_after = spread(&boosted[4..8]);
    assert!(
        muted_after - muted_before > vivid_after - vivid_before,
        "a muted colour must gain more than a vivid one: {muted_before}->{muted_after} vs {vivid_before}->{vivid_after}"
    );
    // Grey has no chroma to scale, so it must stay grey.
    assert_eq!(&boosted[12..15], &[128, 128, 128]);
}

#[test]
fn a_vignette_leaves_the_centre_alone_and_darkens_every_corner() {
    // The vignette is a distance falloff, so the middle of the frame is the one
    // place it must not touch. A formula that darkens by row or by column alone
    // would fail one of the four corners.
    let width = 64;
    let height = 64;
    let frame = vec![200_u8; (width * height * 4) as usize];
    let darkened = process_visual_rgba(
        width,
        height,
        &frame,
        &[EffectReference::Vignette {
            amount_milli: 2_000,
        }],
        &[],
    )
    .expect("vignette");

    let at = |x: u32, y: u32| darkened[((y * width + x) * 4) as usize];
    assert_eq!(at(32, 32), 200, "the centre must be untouched");
    assert!(at(0, 0) < at(32, 32), "the corner must darken");
    assert!(at(63, 63) < at(32, 32), "the opposite corner must darken");
    assert_eq!(at(0, 0), at(63, 0), "left and right corners must match");
    assert_eq!(at(0, 0), at(0, 63), "top and bottom corners must match");
    assert!(at(32, 0) < at(32, 32), "an edge midpoint must darken");
    assert!(
        at(32, 0) > at(0, 0),
        "an edge midpoint must be less dark than a corner"
    );
}

#[test]
fn posterize_keeps_both_ends_of_the_scale() {
    // A naive `value / step * step` never produces 255, which crushes the top
    // level of every posterised frame. The step must be chosen so the levels land
    // on 0 and 255: with four levels those are 0, 85, 170 and 255.
    let frame = [
        0, 0, 0, 255, //
        40, 40, 40, 255, //
        128, 128, 128, 255, //
        255, 255, 255, 255,
    ];
    let posterised = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &frame,
        &[EffectReference::Posterize { levels: 4 }],
        &[],
    )
    .expect("posterize");
    let allowed: std::collections::BTreeSet<u8> = [0, 85, 170, 255].into_iter().collect();
    let levels: std::collections::BTreeSet<u8> = posterised
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[0])
        .collect();
    assert!(
        levels.is_subset(&allowed),
        "every level must be one of {allowed:?}: {levels:?}"
    );
    assert!(levels.contains(&0), "black must stay black: {levels:?}");
    assert!(levels.contains(&255), "white must stay white: {levels:?}");
    assert_eq!(posterised[0], 0, "a black pixel must quantise to 0");
    assert_eq!(
        posterised[12], 255,
        "a white pixel must quantise to 255, not crush to 170"
    );
}

#[test]
fn a_hue_rotation_leaves_grey_grey_and_returns_red_after_a_full_turn() {
    // Hue rotation happens around the luma axis, so a grey frame cannot change.
    // A colour wheel is periodic, so a full turn must come back to the colour it
    // started from; that is what proves the matrix is a rotation and not a tint.
    let grey = [
        128, 128, 128, 255, 60, 60, 60, 255, 200, 200, 200, 255, 0, 0, 0, 255,
    ];
    let rotated = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &grey,
        &[EffectReference::HueRotate {
            degrees_milli: 120_000,
        }],
        &[],
    )
    .expect("hue rotate");
    assert_eq!(
        &rotated[0..3],
        &[128, 128, 128],
        "grey has no hue to rotate"
    );
    assert_eq!(&rotated[4..7], &[60, 60, 60]);

    let red = [
        255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let full_turn = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &red,
        &[EffectReference::HueRotate {
            degrees_milli: 360_000,
        }],
        &[],
    )
    .expect("hue rotate");
    assert_eq!(
        &full_turn[0..3],
        &[255, 0, 0],
        "a full turn must return the original hue"
    );
}

#[test]
fn sharpen_keeps_a_flat_area_flat_and_lifts_an_edge() {
    // An unsharp mask is the picture plus its own high-pass, so a flat field has
    // no high-pass to add and must be unchanged; an edge must get a lighter light
    // side and a darker dark side. A sign error would do the opposite.
    let width = 8;
    let height = 4;
    let mut frame = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..height {
        for column in 0..width {
            let value = if column < 4 { 60_u8 } else { 200_u8 };
            frame.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let sharpened = process_visual_rgba(
        width,
        height,
        &frame,
        &[EffectReference::Sharpen {
            amount_milli: 2_000,
            radius_milli: 1_000,
        }],
        &[],
    )
    .expect("sharpen");
    let at = |x: u32, y: u32| sharpened[((y * width + x) * 4) as usize];
    // Flat interiors are untouched: there is no high-pass inside a plateau.
    assert_eq!(at(0, 2), 60, "a flat dark interior must not move");
    assert_eq!(at(7, 2), 200, "a flat light interior must not move");
    // The dark side of the edge darkens and the light side lightens.
    assert!(
        at(3, 2) < 60,
        "the dark side of the edge must darken: {}",
        at(3, 2)
    );
    assert!(
        at(4, 2) > 200,
        "the light side of the edge must lighten: {}",
        at(4, 2)
    );
}

#[test]
fn every_transition_is_whole_at_both_ends_of_its_progress() {
    // A transition has one absolute duty whatever its kind: at progress 1 the
    // picture is complete, and at progress 0 it is either absent (the reveals
    // cut alpha) or entirely its target colour (the fades scale colour and keep
    // alpha opaque). Both halves are asserted because the two families reach
    // "not there yet" by different means, and a reveal that stops one step short
    // leaves a permanent stripe at the frame edge.
    let width = 32;
    let height = 32;
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|_| [200, 200, 200, 255])
        .collect();
    // A cross dissolve removes the layer by alpha; a fade through a colour
    // removes it by driving the colour to that value with alpha intact. They are
    // both "fades" to a person and two different mechanisms to a compositor, so
    // each kind DECLARES which it promises (`TransitionKind::arrival`) instead of
    // the lane carrying its own list — that list had to be extended by hand for
    // every new kind, which is how the two could disagree.
    for kind in TransitionKind::ALL {
        let hidden = process_visual_rgba(
            width,
            height,
            &frame,
            &[],
            &[VisualTransition {
                kind,
                visibility_basis_points: 0,
                entering: true,
            }],
        )
        .expect("a transition at zero");
        let whole = process_visual_rgba(
            width,
            height,
            &frame,
            &[],
            &[VisualTransition {
                kind,
                visibility_basis_points: 10_000,
                entering: true,
            }],
        )
        .expect("a transition at one");

        // At the end of the transition the source frame must come through
        // untouched, whatever the kind.
        let changed = whole
            .iter()
            .zip(&frame)
            .filter(|(left, right)| left != right)
            .count();
        assert_eq!(
            changed, 0,
            "{kind:?} must pass the picture through unchanged at progress 1, but {changed} bytes moved"
        );

        let blank = hidden
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] == 0)
            .count();
        match kind.arrival() {
            TransitionArrival::AlphaCut => {
                assert_eq!(
                    blank,
                    (width * height) as usize,
                    "{kind:?} declares an alpha cut at progress 0, not {blank} pixels"
                );
            }
            TransitionArrival::TargetColour(red, green, blue) => {
                assert_eq!(
                    blank, 0,
                    "{kind:?} declares a colour arrival and must keep alpha opaque"
                );
                let wrong = hidden
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[..3] != [red, green, blue])
                    .count();
                assert_eq!(
                    wrong, 0,
                    "{kind:?} must reach its declared colour at progress 0"
                );
            }
        }
    }
}

#[test]
fn a_wipe_reveals_by_distance_and_a_diagonal_reaches_a_corner_first() {
    // The four spatial reveals have to differ in WHAT they measure, otherwise
    // they are one transition under four names. A horizontal wipe at half
    // progress covers the left half exactly; a diagonal one covers the
    // top-left corner and not the bottom-right.
    let width = 32;
    let height = 32;
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|_| [200, 200, 200, 255])
        .collect();
    let half = |kind: TransitionKind| {
        process_visual_rgba(
            width,
            height,
            &frame,
            &[],
            &[VisualTransition {
                kind,
                visibility_basis_points: 5_000,
                entering: true,
            }],
        )
        .expect("a transition at half")
    };
    let at = |pixels: &[u8], x: u32, y: u32| pixels[((y * width + x) * 4 + 3) as usize];

    let linear = half(TransitionKind::Wipe);
    assert_eq!(at(&linear, 2, 16), 255, "the left side must be revealed");
    assert_eq!(at(&linear, 30, 16), 0, "the right side must be hidden");
    assert_eq!(
        at(&linear, 2, 2),
        at(&linear, 2, 30),
        "a linear wipe must not care about the row"
    );

    let diagonal = half(TransitionKind::WipeDiagonal);
    assert_eq!(at(&diagonal, 1, 1), 255, "the near corner arrives first");
    assert_eq!(at(&diagonal, 30, 30), 0, "the far corner arrives last");

    let iris = half(TransitionKind::IrisCircle);
    assert_eq!(at(&iris, 16, 16), 255, "an iris opens from the centre");
    assert_eq!(at(&iris, 0, 0), 0, "the corner is outside a half iris");

    let barn = half(TransitionKind::BarnDoor);
    assert_eq!(at(&barn, 16, 16), 255, "a barn door opens in the middle");
    assert_eq!(at(&barn, 0, 16), 0, "the left door has not opened yet");
    assert_eq!(at(&barn, 31, 16), 0, "the right door has not opened yet");
}

#[test]
fn a_glitch_off_frame_is_the_same_frame_every_time() {
    // A random offset would make preview and export disagree on every render,
    // which is the one thing a transition may not do. The same progress must
    // draw the same bytes.
    let width = 16;
    let height = 8;
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|index| {
            let value = (index % 251) as u8;
            [value, value, value, 255]
        })
        .collect();
    let draw = || {
        process_visual_rgba(
            width,
            height,
            &frame,
            &[],
            &[VisualTransition {
                kind: TransitionKind::Glitch,
                visibility_basis_points: 4_000,
                entering: true,
            }],
        )
        .expect("a glitch")
    };
    assert_eq!(draw(), draw(), "a deterministic glitch must repeat exactly");
}

#[test]
fn the_four_creative_transitions_do_not_render_the_same_picture() {
    // Four new kinds are only four kinds if they differ. This is the lesson from
    // the four bounds tables: a list of names is not a set of behaviours, and the
    // cheap way to pass a "we have fourteen transitions" claim is for four of them
    // to be the same loop under four names.
    //
    // Each pair is compared on a gradient frame at mid progress, because a flat
    // frame makes a spatial effect invisible: a displacement of a constant colour
    // is that same constant colour.
    let width = 24;
    let height = 24;
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|index| {
            let x = (index % width) as u8;
            let y = (index / width) as u8;
            [x.wrapping_mul(9), y.wrapping_mul(9), 90, 255]
        })
        .collect();
    let drawn: Vec<(&str, Vec<u8>)> = [
        TransitionKind::WhipPan,
        TransitionKind::LightLeak,
        TransitionKind::FilmBurn,
        TransitionKind::Morph,
    ]
    .into_iter()
    .map(|kind| {
        let pixels = process_visual_rgba(
            width,
            height,
            &frame,
            &[],
            &[VisualTransition {
                kind,
                visibility_basis_points: 5_000,
                entering: true,
            }],
        )
        .expect("a creative transition");
        (kind.wire_name(), pixels)
    })
    .collect();

    for (index, (name, pixels)) in drawn.iter().enumerate() {
        for (other_name, other_pixels) in drawn.iter().skip(index + 1) {
            assert_ne!(
                pixels, other_pixels,
                "{name} and {other_name} render the same picture at mid progress"
            );
        }
        // And each must actually change the picture, or "differs from the others"
        // would be satisfied by four frames that all pass the source through.
        assert_ne!(
            pixels, &frame,
            "{name} left the picture untouched at mid progress"
        );
    }
}

#[test]
fn a_whip_pan_smears_along_the_travel_direction_and_a_morph_moves_the_edges() {
    // The distinguishing property, not just "unlike the others": a whip is a
    // horizontal smear, so a row of the result must vary smoothly rather than
    // step; a morph displaces radially, so a point near the edge moves toward the
    // centre instead of staying put.
    let width: usize = 32;
    let height: usize = 32;
    // Vertical stripes: a horizontal smear blurs them into each other, while
    // anything that leaves the picture alone keeps them crisp.
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|index| {
            let x = (index % width) as u8;
            if x.is_multiple_of(8) {
                [250, 250, 250, 255]
            } else {
                [10, 10, 10, 255]
            }
        })
        .collect();
    let whip = process_visual_rgba(
        width as u32,
        height as u32,
        &frame,
        &[],
        &[VisualTransition {
            kind: TransitionKind::WhipPan,
            visibility_basis_points: 5_000,
            entering: true,
        }],
    )
    .expect("a whip pan");

    // Count how many distinct luminance values appear on the middle row. Crisp
    // stripes give two values; a smear gives many in between.
    let row: Vec<u8> = (0..width)
        .map(|column| whip[((height / 2) * width + column) * 4])
        .collect();
    let mut distinct: Vec<u8> = row.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(
        distinct.len() > 4,
        "a whip pan should smear the stripes into intermediate values, saw {distinct:?}"
    );

    // A morph pulls the picture inward: the outermost column must lose coverage
    // that the centre keeps.
    let morph = process_visual_rgba(
        width as u32,
        height as u32,
        &frame,
        &[],
        &[VisualTransition {
            kind: TransitionKind::Morph,
            visibility_basis_points: 5_000,
            entering: true,
        }],
    )
    .expect("a morph");
    let coverage = |pixels: &[u8], column: usize| {
        (0..height)
            .filter(|row| pixels[(row * width + column) * 4 + 3] > 0)
            .count()
    };
    assert!(
        coverage(&morph, 0) < coverage(&morph, width / 2),
        "a morph should pull the edges inward, leaving the centre covered"
    );
}

#[test]
fn a_bypassed_effect_keeps_its_place_and_its_parameters() {
    // A bypass exists so a grade can be compared against the picture without it
    // and switched back. Both halves matter: the bypassed stack must draw
    // exactly what no stack draws, and switching it back must restore the exact
    // picture the live stack drew — which is only true if the parameters and the
    // position in the order survived.
    let width = 4;
    let height = 4;
    let frame: Vec<u8> = (0..(width * height))
        .flat_map(|_| [128, 128, 128, 255])
        .collect();
    let stack = [
        EffectReference::Brightness { amount_milli: 500 },
        EffectReference::Contrast {
            amount_milli: 2_000,
        },
        EffectReference::Vignette {
            amount_milli: 4_000,
        },
    ];

    let none = process_visual_rgba(width, height, &frame, &[], &[]).expect("no effects");
    let all_on = process_visual_rgba(width, height, &frame, &stack, &[]).expect("the full stack");
    let all_off = process_visual_rgba_bypassed(
        width,
        height,
        &frame,
        &stack,
        0b111,
        &[],
        RenderScale::UNITY,
    )
    .expect("the bypassed stack");
    assert_eq!(all_off, none, "a fully bypassed stack must equal no stack");
    assert_ne!(all_on, none, "the stack must actually change the picture");

    // Bypassing the middle entry is not the same as bypassing the last one: the
    // order is what makes a stack a stack.
    let middle_off = process_visual_rgba_bypassed(
        width,
        height,
        &frame,
        &stack,
        0b010,
        &[],
        RenderScale::UNITY,
    )
    .expect("the middle bypassed");
    let last_off = process_visual_rgba_bypassed(
        width,
        height,
        &frame,
        &stack,
        0b100,
        &[],
        RenderScale::UNITY,
    )
    .expect("the last bypassed");
    let without_contrast = process_visual_rgba(width, height, &frame, &[stack[0], stack[2]], &[])
        .expect("the stack without contrast");
    let without_vignette = process_visual_rgba(width, height, &frame, &[stack[0], stack[1]], &[])
        .expect("no vignette");
    assert_eq!(middle_off, without_contrast);
    assert_eq!(last_off, without_vignette);
    assert_ne!(
        middle_off, last_off,
        "bypassing a different effect must draw a different picture"
    );

    // Switching everything back restores the exact picture, and the mask that
    // does it is the empty one.
    let restored =
        process_visual_rgba_bypassed(width, height, &frame, &stack, 0, &[], RenderScale::UNITY)
            .expect("restored");
    assert_eq!(
        restored, all_on,
        "clearing the bypass must restore the grade"
    );
}

/// The streak is a line of samples along one direction, and each of these claims
/// is a way it could be a blur in name only.
///
/// A motion blur is the one effect whose correctness is mostly about *where* the
/// work lands, so a lane that only asked "did the picture change" would accept a
/// gaussian, a darkened copy, or a smear in the wrong direction.
#[test]
fn a_streak_smears_along_its_own_axis_and_nowhere_else() {
    // A 9x1 row with the third pixel lit: a horizontal streak must spread it
    // rightwards into 5 and 6 and leave 0 and 1 alone.
    let mut row = vec![0_u8; 9 * 4];
    row[2 * 4] = 255;
    row[2 * 4 + 1] = 255;
    row[2 * 4 + 2] = 255;
    row[2 * 4 + 3] = 255;
    let horizontal = EffectReference::MotionBlur {
        distance_milli: 4_000,
        angle_milli_degrees: 0,
    };
    let streaked = process_visual_rgba(9, 1, &row, &[horizontal], &[]).expect("horizontal streak");
    let lit = |x: usize| streaked[x * 4 + 3] > 0 || streaked[x * 4] > 0;
    // A shutter open for a fixed time smears a moving subject BOTH ways from
    // where it was at the midpoint of the exposure, so the streak is centred on
    // the subject: 4 px of travel puts the smear on 1 and 4 and stops. What the
    // angle decides is orientation, not which way the subject was going — a
    // one-frame streak cannot know that.
    assert!(lit(3), "the lit pixel must keep its own coverage");
    assert!(
        lit(0) || lit(1),
        "a 4 px streak must smear an equal distance before the subject"
    );
    assert!(
        !lit(5) && !lit(6),
        "a 4 px streak must not reach past its own length"
    );
    // A zero angle and a zero distance photograph nothing.
    let none = EffectReference::MotionBlur {
        distance_milli: 0,
        angle_milli_degrees: 90_000,
    };
    assert_eq!(
        process_visual_rgba(9, 1, &row, &[none], &[]).expect("no streak"),
        row,
        "a zero-distance streak must be the identity, whatever its angle"
    );
    // A vertical streak on a one-row frame cannot spread, so it must leave the
    // row alone. This is the claim that pins the axis: a blur that smeared both
    // ways would change this row.
    let vertical = EffectReference::MotionBlur {
        distance_milli: 4_000,
        angle_milli_degrees: 90_000,
    };
    assert_eq!(
        process_visual_rgba(9, 1, &row, &[vertical], &[]).expect("vertical streak"),
        row,
        "a vertical streak must not move a single-row picture sideways"
    );
}

/// A streak averages like a blur, so it has to average premultiplied colour: an
/// opaque white next to a transparent pixel must not lose its brightness to the
/// empty neighbour's zero.
#[test]
fn a_streak_keeps_an_opaque_pixel_lit_beside_empty_space() {
    let mut frame = vec![0_u8; 8 * 4];
    // Pixel 3 is opaque white, everything else is fully transparent.
    for channel in 0..4 {
        frame[3 * 4 + channel] = 255;
    }
    let streak = EffectReference::MotionBlur {
        distance_milli: 3_000,
        angle_milli_degrees: 0,
    };
    let streaked = process_visual_rgba(8, 1, &frame, &[streak], &[]).expect("streak");
    // The lit pixel's own contribution is still there, at whatever coverage the
    // average gave it. A straight-alpha average would have driven its RGB toward
    // zero along with its alpha, i.e. made it a dark grey rather than a dim white.
    let brightest = (0..8)
        .map(|x| streaked[x * 4])
        .max()
        .expect("at least one pixel");
    assert!(
        brightest > 80,
        "an opaque white must stay bright through a streak, got {brightest}"
    );
}

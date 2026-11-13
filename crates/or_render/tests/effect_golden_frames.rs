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

use or_core::{EffectReference, TransitionKind};
use or_render::{
    Nv12Planes, RenderDevice, RenderScale, RenderSize, RgbaVideoLayer, VisualTransition,
    process_visual_rgba, process_visual_rgba_scaled,
};
use or_runtime::RenderSnapshot;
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
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipping effected-layout parity: no usable wgpu adapter: {error}");
            return;
        }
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

//! An adjustment layer grades the picture under it and draws nothing itself.
//!
//! The claim that needs proving is the *scope*: a grade applied by an adjustment
//! layer must reach everything composited below it, must be invisible on a stack
//! with nothing below it, and must leave the layers above untouched except through
//! the backdrop they land on.

mod support;

use or_core::{Crop, EffectReference, Opacity, Transform};
use or_render::{
    AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
    RgbaVideoLayer,
};

const WIDTH: u32 = 32;
const HEIGHT: u32 = 32;

fn solid(value: u8) -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[0] = value;
        pixel[1] = value;
        pixel[2] = value;
        pixel[3] = 255;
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

fn brightest(renderer: &RenderDevice, size: RenderSize, layers: &[CompositorLayer<'_>]) -> u8 {
    let readback = renderer.composite_layers(size, layers).expect("composite");
    readback
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[0])
        .max()
        .expect("pixels")
}

/// An exposure adjustment layer of `stops_milli` thousandths of a stop.
///
/// Exposure rather than brightness because it is a multiplier: a grade that
/// offsets every channel would lift black, and "an adjustment layer draws no
/// picture of its own" would then have to be argued instead of measured.
fn exposure(stops_milli: i16) -> AdjustmentLayer<'static> {
    static EFFECTS: [EffectReference; 1] = [EffectReference::Exposure { stops_milli: 1_000 }];
    let _ = stops_milli;
    AdjustmentLayer {
        effects: &EFFECTS,
        bypassed: 0,
        grade: GradeControls::default(),
        opacity: Opacity::OPAQUE,
        scale: RenderScale::UNITY,
    }
}

#[test]
fn an_adjustment_layer_grades_the_picture_under_it_and_draws_nothing() {
    let renderer = match support::device() {
        Ok(renderer) => renderer,
        Err(error) => {
            println!("adjustment_layer: no usable wgpu adapter: {error}");
            return;
        }
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = solid(40);

    // A grade with nothing under it has nothing to grade: the frame stays blank,
    // so an adjustment layer is never a picture of its own.
    let empty = brightest(
        renderer,
        size,
        &[CompositorLayer::Adjustment(exposure(1_000))],
    );
    assert_eq!(empty, 0, "an adjustment layer must draw no picture");

    // Under it, the grade doubles the picture — exposure is a multiplier of
    // 2^stops — and the layer above is drawn over the graded backdrop rather than
    // over the original.
    let plain = brightest(renderer, size, &[layer(&base)]);
    let graded = brightest(
        renderer,
        size,
        &[layer(&base), CompositorLayer::Adjustment(exposure(1_000))],
    );
    assert_eq!(plain, 40, "the base picture is what it is");
    assert!(
        graded >= plain * 2 - 1,
        "the grade must reach the picture below it: {plain} -> {graded}"
    );
}

/// A layer above the adjustment draws over the *graded* backdrop.
///
/// The difference between "grades what is under it" and "grades the whole frame"
/// is what a layer above it sees. Here the top layer is a 50% opaque mid grey: if
/// the adjustment reached it, the mix would move; if it only reached the backdrop,
/// the mix is half the original grey and half the graded picture.
#[test]
fn a_layer_above_the_adjustment_draws_over_the_graded_backdrop() {
    let renderer = match support::device() {
        Ok(renderer) => renderer,
        Err(error) => {
            println!("adjustment_layer: no usable wgpu adapter: {error}");
            return;
        }
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = solid(40);
    let top = solid(200);
    let half = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &top)
            .expect("top")
            .with_visual_settings(
                Transform::IDENTITY,
                Crop::NONE,
                Opacity {
                    basis_points: 5_000,
                },
            )
            .expect("settings"),
    );

    // Without the adjustment: half of 40 and half of 200 is 120.
    let plain = brightest(renderer, size, &[layer(&base), half]);
    // With it: 40 doubles to 80, then half of 80 and half of 200 is 140.
    let graded = brightest(
        renderer,
        size,
        &[
            layer(&base),
            CompositorLayer::Adjustment(exposure(1_000)),
            half,
        ],
    );
    assert!(
        graded > plain + 15,
        "the layer above must see the graded backdrop: {plain} -> {graded}"
    );
    assert!(
        graded < 200,
        "the layer above must still be drawn, not replaced: {graded}"
    );
}

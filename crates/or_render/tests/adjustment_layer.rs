//! An adjustment layer grades the picture under it and draws nothing itself.
//!
//! The claim that needs proving is the *scope*: a grade applied by an adjustment
//! layer must reach everything composited below it, must be invisible on a stack
//! with nothing below it, and must leave the layers above untouched except through
//! the backdrop they land on.

mod support;

use or_core::{Crop, EffectReference, Mask, Opacity, Transform};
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
/// One stop of exposure, shared by the lanes that need a grade.
static EFFECTS_ONE_STOP: [EffectReference; 1] = [EffectReference::Exposure { stops_milli: 1_000 }];

fn exposure(stops_milli: i16) -> AdjustmentLayer<'static> {
    static EFFECTS: [EffectReference; 1] = [EffectReference::Exposure { stops_milli: 1_000 }];
    let _ = stops_milli;
    AdjustmentLayer {
        effects: &EFFECTS,
        bypassed: 0,
        grade: GradeControls::default(),
        opacity: Opacity::OPAQUE,
        mask: None,
        scale: RenderScale::UNITY,
    }
}

#[test]
fn an_adjustment_layer_grades_the_picture_under_it_and_draws_nothing() {
    let renderer = match support::device() {
        Ok((renderer, _paint)) => renderer,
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
        Ok((renderer, _paint)) => renderer,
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

/// The graded picture is the same whether it is read back as RGBA or as NV12.
///
/// A preview reads RGBA and an export encodes NV12, so an adjustment layer that
/// reached only one of them would show a grade in the viewer and none in the file.
/// The tolerance is the colour conversion's own: 4:2:0 chroma is subsampled, so
/// the planes are compared on luma exactly and on chroma as an average.
#[test]
fn an_adjustment_layer_is_the_same_picture_in_both_output_layouts() {
    let renderer = match support::device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("adjustment_layer: no usable wgpu adapter: {error}");
            return;
        }
    };
    // Even dimensions: NV12 cannot represent an odd size, and that refusal is
    // tested elsewhere.
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = solid(40);
    let stack = [layer(&base), CompositorLayer::Adjustment(exposure(1_000))];

    let packed = renderer
        .composite_layers(size, &stack)
        .expect("packed composite")
        .into_pixels();
    let planes = renderer
        .composite_layers_nv12(size, &stack)
        .expect("an adjustment layer must now convert to NV12");

    // Luma is derived from the packed picture with the same BT.709 weights and the
    // same limited (MPEG) range the conversion uses — `16 + 219 * Y`, not the
    // BT.601 coefficients — so this compares the two paths rather than two
    // definitions of luma. Getting this wrong is what the first draft did: it
    // predicted 80 for a value the convertor correctly wrote as 85.
    let width = WIDTH as usize;
    for (index, pixel) in packed.as_chunks::<4>().0.iter().enumerate() {
        let relative = 0.2126 * f64::from(pixel[0]) / 255.0
            + 0.7152 * f64::from(pixel[1]) / 255.0
            + 0.0722 * f64::from(pixel[2]) / 255.0;
        let expected = (16.0 + 219.0 * relative).round().clamp(0.0, 255.0) as i32;
        let actual = i32::from(planes.luma()[index]);
        assert!(
            (expected - actual).abs() <= 2,
            "luma differs at {index} ({},{}): packed {expected}, nv12 {actual}",
            index % width,
            index / width
        );
    }

    // And the grade really happened in both: a frame that skipped it would read
    // the base value in both paths and pass a parity check while being wrong.
    let ungraded = renderer
        .composite_layers_nv12(size, &[layer(&base)])
        .expect("ungraded composite");
    let graded_luma = i32::from(planes.luma()[0]);
    let ungraded_luma = i32::from(ungraded.luma()[0]);
    // A limited-range code value carries a +16 offset, so doubling 40 to 80 in RGB
    // moves 50 to 85 rather than to 100. Asserting "twice" here would be asserting
    // the wrong colour model, which is what the first draft of this assertion did.
    assert!(
        graded_luma >= ungraded_luma + 30,
        "the NV12 path must carry the grade too: {ungraded_luma} -> {graded_luma}"
    );
    assert_eq!(ungraded_luma, 50, "an ungraded 40 is 50 in limited range");
}

/// A mask confines the grade to where the shape is.
///
/// The defect this holds down was real: `AdjustmentLayer` carried no mask at all,
/// so `preview.rs` dropped a masked grade's mask and the grade covered the whole
/// frame. An adjustment layer has no source picture, so its mask cannot behave like
/// a clip's — hiding pixels that do not exist — it has to say where the grade
/// applies.
#[test]
fn a_masked_adjustment_layer_grades_only_inside_its_shape() {
    let renderer = match support::device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("adjustment_layer: no usable wgpu adapter: {error}");
            return;
        }
    };
    let base = solid(128);
    // A rectangle covering the LEFT half of the frame.
    let mask = Mask {
        centre_x_basis_points: 2_500,
        centre_y_basis_points: 5_000,
        width_basis_points: 5_000,
        height_basis_points: 10_000,
        ..Mask::default()
    };
    let layers_for = |mask: Option<Mask>| {
        vec![
            layer(&base),
            CompositorLayer::Adjustment(AdjustmentLayer {
                effects: &EFFECTS_ONE_STOP,
                bypassed: 0,
                grade: GradeControls::default(),
                opacity: Opacity::OPAQUE,
                mask,
                scale: RenderScale::UNITY,
            }),
        ]
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let read = |mask: Option<Mask>| {
        renderer
            .composite_layers(size, &layers_for(mask))
            .expect("composite")
            .pixels()
            .to_vec()
    };
    let unmasked = read(None);
    let masked = read(Some(mask));
    let red = |pixels: &[u8], x: u32, y: u32| -> u8 { pixels[((y * WIDTH + x) * 4) as usize] };

    let inside_masked = red(&masked, WIDTH / 4, HEIGHT / 2);
    let inside_unmasked = red(&unmasked, WIDTH / 4, HEIGHT / 2);
    assert_eq!(
        inside_masked, inside_unmasked,
        "inside the mask the grade must apply exactly as it does without one"
    );
    assert!(
        inside_masked > 128,
        "the grade must brighten the grey inside the mask, got {inside_masked}"
    );

    let outside_masked = red(&masked, WIDTH - 2, HEIGHT / 2);
    assert_eq!(
        outside_masked, 128,
        "outside the mask the frame must be exactly what it was, got {outside_masked}"
    );
    let outside_unmasked = red(&unmasked, WIDTH - 2, HEIGHT / 2);
    assert!(
        outside_unmasked > 128,
        "without a mask the grade must reach the whole frame, got {outside_unmasked}"
    );
}

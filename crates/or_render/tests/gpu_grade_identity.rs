//! A pointwise grade drawn on the device must draw the same bytes as the CPU one.
//!
//! An adjustment layer whose effects all have a coefficient form is graded by a
//! fragment shader instead of a host-side rewrite. That is only an optimisation if
//! it is the SAME grade: a faster picture that differs by one code value is a
//! different product, and this project already demands byte-identical banded and
//! fused passes.
//!
//! Identity is structural rather than lucky. Every scalar the shader needs is
//! derived in Rust by the same expression `pointwise_pass` uses, and the shader
//! only adds, multiplies, rounds half away from zero and clamps:
//!
//! * `2^stops` is computed in Rust, because WGSL's `powf` is one ULP from ours and
//!   diverged in 44 of 16 384 bytes when the probe let the shader do it;
//! * the hue-rotate weights are computed in Rust for the same reason;
//! * the shader rounds with `floor(x + 0.5)`, because WGSL's `round` rounds half to
//!   even while Rust's `round` rounds half away from zero.
//!
//! What is proved here is the comparison a person can see: the compositor's answer
//! against the CPU effect pipeline's answer, over a ramp that holds every code
//! value, for every kind, mixed, neutral, bypassed, and for a stack the shader
//! cannot draw (which must fall back rather than under-apply).

mod support;

use or_core::{Crop, EffectReference, Opacity, Transform};
use or_render::{
    AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
    RgbaVideoLayer, process_visual_rgba_fully_graded,
};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 256;

/// Every code value in each channel, so a rounding difference cannot hide.
fn ramp() -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let index = index as u32;
        pixel[0] = (index & 255) as u8;
        pixel[1] = ((index >> 8) & 255) as u8;
        pixel[2] = ((index * 37 + 11) & 255) as u8;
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

fn adjustment(effects: &[EffectReference], bypassed: u32) -> CompositorLayer<'_> {
    CompositorLayer::Adjustment(AdjustmentLayer {
        effects,
        bypassed,
        grade: GradeControls {
            wheels: None,
            curves: None,
            lut: None,
        },
        opacity: Opacity::OPAQUE,
        mask: None,
        scale: RenderScale::UNITY,
    })
}

/// What the CPU effect pipeline draws for the same stack, as the reference.
fn expected(pixels: &[u8], effects: &[EffectReference], bypassed: u32) -> Vec<u8> {
    process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        pixels,
        effects,
        bypassed,
        &[],
        RenderScale::UNITY,
        GradeControls {
            wheels: None,
            curves: None,
            lut: None,
        },
    )
    .expect("the CPU reference draws")
}

/// What the compositor draws for one layer under an adjustment layer.
fn got(
    renderer: &RenderDevice,
    size: RenderSize,
    pixels: &[u8],
    effects: &[EffectReference],
    bypassed: u32,
) -> Vec<u8> {
    let layers = [layer(pixels), adjustment(effects, bypassed)];
    renderer
        .composite_layers(size, &layers)
        .expect("composite")
        .pixels()
        .to_vec()
}

fn differing(expected: &[u8], got: &[u8]) -> (usize, u8) {
    let count = expected
        .iter()
        .zip(got)
        .filter(|(left, right)| left != right)
        .count();
    let worst = expected
        .iter()
        .zip(got)
        .map(|(left, right)| left.abs_diff(*right))
        .max()
        .unwrap_or(0);
    (count, worst)
}

#[test]
fn every_pointwise_kind_draws_the_same_bytes_as_the_cpu_pipeline() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    let cases: [EffectReference; 9] = [
        EffectReference::Brightness { amount_milli: 306 },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
        EffectReference::Saturation { amount_milli: 900 },
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::Temperature { amount_milli: 400 },
        EffectReference::Tint { amount_milli: -250 },
        EffectReference::Vibrance { amount_milli: 500 },
        EffectReference::Posterize { levels: 12 },
        EffectReference::HueRotate {
            degrees_milli: 60_000,
        },
    ];
    for effect in cases {
        let want = expected(&source, &[effect], 0);
        let have = got(renderer, size, &source, &[effect], 0);
        let (count, worst) = differing(&want, &have);
        assert_eq!(
            count, 0,
            "{effect:?} differed in {count} bytes, worst {worst}"
        );
    }
}

#[test]
fn a_mixed_stack_draws_the_same_bytes_as_the_cpu_pipeline() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    // Nine effects in an order where each one sees what the previous one left, so a
    // difference in any one of them shows up in the rest.
    let stack: [EffectReference; 9] = [
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
        EffectReference::Saturation { amount_milli: 900 },
        EffectReference::Exposure { stops_milli: 250 },
        EffectReference::Temperature { amount_milli: 300 },
        EffectReference::Tint { amount_milli: -180 },
        EffectReference::Vibrance { amount_milli: 450 },
        EffectReference::HueRotate {
            degrees_milli: -35_000,
        },
        EffectReference::Posterize { levels: 9 },
    ];
    let want = expected(&source, &stack, 0);
    let have = got(renderer, size, &source, &stack, 0);
    let (count, worst) = differing(&want, &have);
    assert_eq!(
        count, 0,
        "a nine-effect stack differed in {count} bytes, worst {worst}"
    );
}

#[test]
fn a_neutral_stack_changes_nothing() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    // Every value here IS the identity: contrast and saturation at 1.000, the rest
    // at zero. Both paths leave them out of the run rather than rewriting every
    // pixel to the byte it already held.
    let neutral: [EffectReference; 4] = [
        EffectReference::Brightness { amount_milli: 0 },
        EffectReference::Contrast {
            amount_milli: 1_000,
        },
        EffectReference::Saturation {
            amount_milli: 1_000,
        },
        EffectReference::Exposure { stops_milli: 0 },
    ];
    let have = got(renderer, size, &source, &neutral, 0);
    assert_eq!(have, source, "a neutral grade changed the picture");
}

#[test]
fn a_stack_the_shader_cannot_draw_falls_back_to_the_cpu() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    // A blur reads neighbouring pixels, so it has no coefficient form. The
    // compositor must grade the whole stack on the host rather than drawing the
    // exposure on the device and quietly leaving the blur out.
    let stack: [EffectReference; 2] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::GaussianBlur {
            radius_milli: 2_000,
        },
    ];
    let want = expected(&source, &stack, 0);
    let have = got(renderer, size, &source, &stack, 0);
    assert_eq!(have, want, "the fallback drew a different picture");
}

#[test]
fn a_bypassed_effect_is_not_drawn() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    let stack: [EffectReference; 2] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::Brightness { amount_milli: 400 },
    ];
    // Bit 1 set switches the brightness off. The device path must read the same mask
    // the CPU run reads, or a bypassed slider would still change the picture.
    let want = expected(&source, &stack, 0b10);
    let have = got(renderer, size, &source, &stack, 0b10);
    assert_eq!(have, want, "a bypassed effect was drawn anyway");
}

#[test]
fn a_drawable_grade_really_is_drawn_on_the_device() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    // The identity lanes above would also pass if the compositor ignored the shader
    // and always took the host path, which is exactly the regression a "GPU path"
    // can quietly be. This counts the passes actually submitted.
    let stack: [EffectReference; 2] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::Saturation {
            amount_milli: 1_400,
        },
    ];
    let before = RenderDevice::graded_adjustments();
    let _ = got(renderer, size, &source, &stack, 0);
    assert!(
        RenderDevice::graded_adjustments() > before,
        "a drawable grade did not reach the device pass"
    );
}

#[test]
fn an_export_of_a_drawable_grade_converts_on_the_device() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    let stack: [EffectReference; 2] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::Saturation {
            amount_milli: 1_400,
        },
    ];
    // The export path was refused for an adjustment layer while the grade was a host
    // pass, because the picture had to come back before it could be converted. A
    // device grade is already a texture, so the planes come back instead of pixels —
    // and the conversion must be the one every other frame takes.
    let graded = expected(&source, &stack, 0);
    let pixels = got(renderer, size, &source, &stack, 0);
    assert_eq!(pixels, graded, "the graded picture changed");

    let layers = [layer(&source), adjustment(&stack, 0)];
    let planes = renderer
        .composite_layers_nv12(size, &layers)
        .expect("an export converts on the device");
    let from_pixels = renderer
        .nv12_from_pixels(size, &graded)
        .expect("the reference conversion");
    assert_eq!(
        planes.luma(),
        from_pixels.luma(),
        "luma differs from the reference"
    );
    assert_eq!(
        planes.chroma(),
        from_pixels.chroma(),
        "chroma differs from the reference"
    );
}

#[test]
fn an_export_of_an_undrawable_grade_still_takes_the_host_route() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    let stack: [EffectReference; 2] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::GaussianBlur {
            radius_milli: 2_000,
        },
    ];
    let layers = [layer(&source), adjustment(&stack, 0)];
    // A blur cannot be drawn by the coefficient shader, so the export reads the
    // picture back, grades it on the host and converts afterwards. It must still
    // produce the reference planes exactly.
    let planes = renderer
        .composite_layers_nv12(size, &layers)
        .expect("the host route still exports");
    let graded = expected(&source, &stack, 0);
    let from_pixels = renderer
        .nv12_from_pixels(size, &graded)
        .expect("the reference conversion");
    assert_eq!(
        planes.luma(),
        from_pixels.luma(),
        "luma differs from the reference"
    );
    assert_eq!(
        planes.chroma(),
        from_pixels.chroma(),
        "chroma differs from the reference"
    );
}

#[test]
fn a_pending_export_pipelines_a_drawable_grade() {
    let Some(renderer) = support::device().ok() else {
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = ramp();
    let stack: [EffectReference; 1] = [EffectReference::Exposure { stops_milli: 300 }];
    let drawable = [layer(&source), adjustment(&stack, 0)];
    // Queued rather than refused: the grade never touches the host, so the conversion
    // can be registered without waiting for the picture to come back. A frame that
    // had to be graded in the host could not offer this contract at all.
    let pending = renderer
        .composite_layers_nv12_pending(size, &drawable)
        .expect("a drawable grade pipelines");
    pending.resolve().expect("the queued conversion resolves");
}

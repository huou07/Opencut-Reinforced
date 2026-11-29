//! Where a neighbourhood effect's milliseconds go, on this named host.
//!
//! `#[ignore]`d by default: a measurement lane, not a pass/fail test. Run it in
//! `--release`; a debug build is one to two orders of magnitude slower for the
//! CPU effect arithmetic, so a debug run says nothing about the product.
//!
//! `docs/evidence/2026-11-21/effect-stack-cost.md` left one named cost behind:
//! after the identity fix, the blur-class effects are the largest line in a
//! realistic stack (gaussian 8 px 16.48 ms, clarity at a 20 000 milli radius
//! 19.03 ms at 1920x1080 on the M5). "They need a second backend" was the
//! conclusion; this lane asks the cheaper question first — of those 16 ms, how
//! much is the two running-sum passes, how much is the premultiply pair around
//! them, and how much is the buffer the pass writes into?
use or_core::EffectReference;
use or_render::process_visual_rgba;
use std::time::Instant;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const WARMUP: usize = 3;
const RUNS: usize = 20;

/// A picture with structure in it, so nothing is short-circuited by a uniform
/// frame: a diagonal ramp with a few hard steps and a real alpha channel.
fn source_at(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let step = if ((x / 64) + (y / 64)) % 3 == 0 {
                40
            } else {
                0
            };
            bytes.push(((x + y + step) % 256) as u8);
            bytes.push(((x * 2 + step) % 256) as u8);
            bytes.push(((y * 3 + step) % 256) as u8);
            bytes.push(255);
        }
    }
    bytes
}

fn source() -> Vec<u8> {
    source_at(WIDTH, HEIGHT)
}

/// A 1080p frame with REAL partial alpha, which is the frame a blur pays for.
///
/// The ramp above is opaque, and `premultiply_in_place` returns immediately for
/// an opaque pixel — so a lane built only on it measures the blur passes and says
/// nothing about the premultiply pair each of them wraps. Titles, badges, motion
/// scenes and most overlays carry partial alpha, which is the case the pair
/// exists for.
fn alpha_source() -> Vec<u8> {
    let mut bytes = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let alpha = ((x * 255) / WIDTH) as u8;
            bytes.push(((x + y) % 256) as u8);
            bytes.push(((x * 2) % 256) as u8);
            bytes.push(((y * 3) % 256) as u8);
            bytes.push(alpha);
        }
    }
    bytes
}

fn measure(label: &str, mut run: impl FnMut() -> usize) {
    for _ in 0..WARMUP {
        let _ = run();
    }
    let mut samples = Vec::with_capacity(RUNS);
    let mut bytes = 0;
    for _ in 0..RUNS {
        let started = Instant::now();
        bytes = run();
        samples.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "BLUR_COST {label} median_ms={:.3} min_ms={:.3} bytes={bytes}",
        samples[samples.len() / 2],
        samples[0]
    );
}

#[test]
#[ignore = "measurement lane"]
fn where_a_blur_spends_its_time() {
    let pixels = source();
    let length = pixels.len();
    measure("none", || {
        process_visual_rgba(WIDTH, HEIGHT, &pixels, &[], &[])
            .expect("no effects")
            .len()
    });
    for radius_milli in [8_000_u32, 20_000] {
        let gaussian = [EffectReference::GaussianBlur { radius_milli }];
        measure(&format!("gaussian_{radius_milli}"), || {
            process_visual_rgba(WIDTH, HEIGHT, &pixels, &gaussian, &[])
                .expect("blur")
                .len()
        });
        let clarity = [EffectReference::Clarity {
            amount_basis_points: 3_500,
            radius_milli,
        }];
        measure(&format!("clarity_{radius_milli}"), || {
            process_visual_rgba(WIDTH, HEIGHT, &pixels, &clarity, &[])
                .expect("clarity")
                .len()
        });
    }
    // The same effect on a frame too small to band, where the arithmetic is what
    // the pass costs instead of the memory traffic. This is the row that answers
    // "did removing the division help", because at 1080p the two passes are
    // already split across cores and bound by bandwidth rather than by ALU.
    for (side, label) in [
        (400_u32, "small_400_gaussian_8000"),
        (400, "small_400_clarity_8000"),
    ] {
        let small = source_at(side, side);
        let effects = if label.contains("clarity") {
            vec![EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 8_000,
            }]
        } else {
            vec![EffectReference::GaussianBlur {
                radius_milli: 8_000,
            }]
        };
        measure(label, || {
            process_visual_rgba(side, side, &small, &effects, &[])
                .expect("small frame")
                .len()
        });
    }
    // The same effects on a frame with real partial alpha: this is the row that
    // shows the premultiply pair around the passes, and the only row where the
    // difference between a serial and a banded premultiply is visible at all.
    let translucent = alpha_source();
    for (label, effects) in [
        (
            "alpha_gaussian_8000",
            vec![EffectReference::GaussianBlur {
                radius_milli: 8_000,
            }],
        ),
        (
            "alpha_clarity_8000",
            vec![EffectReference::Clarity {
                amount_basis_points: 3_500,
                radius_milli: 8_000,
            }],
        ),
    ] {
        measure(label, || {
            process_visual_rgba(WIDTH, HEIGHT, &translucent, &effects, &[])
                .expect("translucent frame")
                .len()
        });
    }
    // The allocation and zeroing the passes pay for, on its own.
    measure("alloc_zero", || {
        let mut bytes: Vec<u8> = Vec::new();
        bytes.try_reserve_exact(length).expect("reserve");
        bytes.resize(length, 0);
        bytes.len()
    });
    // A plain copy of the frame, which is what the input clone costs.
    measure("copy", || pixels.clone().len());
}

/// A blur boundary over a standing picture: the device pass against the host one.
///
/// `#[ignore]`d like the rest of this file. The interesting number is not the blur
/// alone — `gpu_blur_identity` proves the two agree byte for byte — but the whole
/// boundary, because the host route pays a full composite and a grade over the
/// picture while the device route pays two passes on a texture it already has.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_blur_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
        RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_BLUR_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::GaussianBlur {
        radius_milli: 8_000,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    RenderDevice::forget_graded_adjustments();
    let on_device = measure(None);
    let device_passes = RenderDevice::blurred_adjustments();
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_BLUR_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms \
         device_passes={device_passes} delta={:.3}ms",
        on_host - on_device
    );
    assert!(
        device_passes >= 1,
        "the device case must actually take the device route, or this row compares two host runs"
    );
}

/// A blur boundary with a pointwise run on each side, device against host.
///
/// This is the shape a real grade takes — a lift, a blur and a contrast — and the
/// number that matters is the whole boundary, because the runs would otherwise be
/// three host passes over the frame.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_blur_stack_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
        RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_BLUR_STACK device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::GaussianBlur {
            radius_milli: 8_000,
        },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
    ];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    RenderDevice::forget_graded_adjustments();
    let on_device = measure(None);
    let device_passes = RenderDevice::blurred_adjustments();
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_BLUR_STACK 1920x1080 device={on_device:.3}ms host={on_host:.3}ms \
         device_passes={device_passes} delta={:.3}ms",
        on_host - on_device
    );
    assert!(
        device_passes >= 1,
        "the device case must take the device route, or this row compares two host runs"
    );
}

/// TWO neighbourhood effects in one boundary: a sharpen then a clarity.
///
/// The shape a real "clean it up" grade takes, and the one a plan of a single stage
/// could not draw. Both stages are individually byte-identical to their host
/// counterparts, so the number here is the whole boundary.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_two_neighbourhood_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
        RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_TWO_NEIGHBOURHOODS device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [
        EffectReference::Sharpen {
            amount_milli: 600,
            radius_milli: 3_000,
        },
        EffectReference::Clarity {
            amount_basis_points: 5_000,
            radius_milli: 8_000,
        },
    ];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    RenderDevice::forget_graded_adjustments();
    let on_device = measure(None);
    let device_passes = RenderDevice::blurred_adjustments();
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_TWO_NEIGHBOURHOODS 1920x1080 device={on_device:.3}ms host={on_host:.3}ms \
         device_passes={device_passes} delta={:.3}ms",
        on_host - on_device
    );
    assert!(
        device_passes >= 1,
        "the device case must take the device route, or this row compares two host runs"
    );
}

/// A clarity boundary: device against host, at the radius and strength the product's
/// own clarity preset uses.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_clarity_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
        RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_CLARITY_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::Clarity {
        amount_basis_points: 6_000,
        radius_milli: 8_000,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    RenderDevice::forget_graded_adjustments();
    let on_device = measure(None);
    let device_passes = RenderDevice::blurred_adjustments();
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_CLARITY_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms \
         device_passes={device_passes} delta={:.3}ms",
        on_host - on_device
    );
    assert!(
        device_passes >= 1,
        "the device case must take the device route"
    );
}

/// A glow boundary: device against host.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_glow_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
        RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_GLOW_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::Glow {
        radius_milli: 8_000,
        amount_basis_points: 4_000,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    RenderDevice::forget_graded_adjustments();
    let on_device = measure(None);
    let device_passes = RenderDevice::blurred_adjustments();
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_GLOW_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms \
         device_passes={device_passes} delta={:.3}ms",
        on_host - on_device
    );
    assert!(
        device_passes >= 1,
        "the device case must take the device route"
    );
}

/// A grain boundary: device against host.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_grain_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderScale, RenderSize, RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_GRAIN_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::Grain {
        amount_basis_points: 5_000,
        size_hundredths: 2,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    let on_device = measure(None);
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_GRAIN_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms delta={:.3}ms",
        on_host - on_device
    );
}

/// A sharpen boundary: device against host.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_sharpen_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderScale, RenderSize, RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_SHARPEN_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::Sharpen {
        amount_milli: 800,
        radius_milli: 2_000,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    let on_device = measure(None);
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_SHARPEN_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms delta={:.3}ms",
        on_host - on_device
    );
}

/// A VHS boundary: device against host.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_vhs_boundary_is_cheaper_on_the_device_than_on_the_host() {
    use or_core::{Crop, Mask, Opacity, Transform};
    use or_render::{
        AdjustmentLayer, CompositorLayer, GradeControls, RenderScale, RenderSize, RgbaVideoLayer,
    };

    let Ok(device) = or_render::RenderDevice::shared() else {
        println!("OR_VHS_BOUNDARY device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = source_at(WIDTH, HEIGHT);
    let effects = [EffectReference::Vhs {
        chroma_shift_milli: 2_000,
        scanline_basis_points: 5_000,
    }];
    let grade = GradeControls {
        wheels: None,
        curves: None,
        lut: None,
    };
    let layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings"),
    );

    let measure = |mask: Option<Mask>| -> f64 {
        let boundary = CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &effects,
            bypassed: 0,
            grade,
            opacity: Opacity::OPAQUE,
            mask,
            scale: RenderScale::UNITY,
        });
        let layers = [layer, boundary];
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = device.composite_layers(size, &layers);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &layers);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        samples[samples.len() / 2]
    };

    let on_device = measure(None);
    let on_host = measure(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    println!(
        "OR_VHS_BOUNDARY 1920x1080 device={on_device:.3}ms host={on_host:.3}ms delta={:.3}ms",
        on_host - on_device
    );
}

/// A transition on a standing frame: what it actually costs, before deciding whether a
/// device path is worth building.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_transition_costs_what_it_costs() {
    use or_core::TransitionKind;

    let source = source_at(WIDTH, HEIGHT);
    let kinds = [
        TransitionKind::CrossDissolve,
        TransitionKind::FadeThroughBlack,
        TransitionKind::Wipe,
        TransitionKind::WipeDiagonal,
        TransitionKind::IrisCircle,
        TransitionKind::BarnDoor,
        TransitionKind::WipeRadial,
        TransitionKind::PushLeft,
        // The three kinds the lane did not cover, so the row's sentence about
        // "transitions" is a measurement of ALL of them rather than of the ones that
        // happened to be listed. Added after reading the enum and finding eleven.
        TransitionKind::Glitch,
        TransitionKind::WhipPan,
        TransitionKind::LightLeak,
    ];
    for kind in kinds {
        let transition = or_render::VisualTransition {
            kind,
            visibility_basis_points: 5_000,
            entering: true,
        };
        let mut samples = Vec::new();
        for _ in 0..WARMUP {
            let _ = or_render::process_visual_rgba(
                WIDTH,
                HEIGHT,
                &source,
                &[],
                std::slice::from_ref(&transition),
            );
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = or_render::process_visual_rgba(
                WIDTH,
                HEIGHT,
                &source,
                &[],
                std::slice::from_ref(&transition),
            );
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        println!(
            "OR_TRANSITION {kind:?} median={:.3}ms min={:.3}ms",
            samples[samples.len() / 2],
            samples[0]
        );
    }
}

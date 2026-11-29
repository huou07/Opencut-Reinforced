//! What an adjustment layer costs, measured before choosing how to build one.
//!
//! An adjustment layer has no picture: it grades everything composited below it.
//! Two shapes can implement that, and they are not close in cost.
//!
//! * **Backdrop on the GPU.** Composite the layers below into a pooled target,
//!   grade that target in one more pass, then composite the rest over it. Costs a
//!   full-frame pass and no transfer.
//! * **Backdrop through the CPU.** Read the target back, run the existing
//!   `process_visual_rgba_fully_graded`, upload the result. Costs two full-frame
//!   transfers per adjustment layer per frame.
//!
//! This lane measures both so the choice is made with a number, as
//! `docs/evidence/2026-11-16/adjustment-layer-design.md` requires. It prints
//! rather than asserting a threshold: a threshold here would be a number chosen to
//! fit whichever answer today's machine gave.
//!
//! Run in **release**: `cargo test --release -p or_render --test adjustment_cost
//! -- --nocapture --ignored`. A debug build's per-pixel `Vec<u8>` loops cost about
//! a hundred times a release build's, and the CPU shape's cost is almost entirely
//! that arithmetic. The first measurement of this lane was taken in debug and led
//! to the wrong shape decision — see
//! `docs/evidence/2026-11-16/adjustment-layer-design.md`.

mod support;

use std::time::Instant;

use or_core::{Crop, EffectReference, Mask, Opacity, Transform};
use or_render::{
    AdjustmentLayer, CompositorLayer, GradeControls, RenderDevice, RenderScale, RenderSize,
    RgbaVideoLayer,
};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn frame(seed: u8) -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        pixel[0] = ((x + u32::from(seed)) % 256) as u8;
        pixel[1] = (y % 256) as u8;
        pixel[2] = seed;
        pixel[3] = 255;
    }
    pixels
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|left, right| left.partial_cmp(right).expect("ordered"));
    samples[samples.len() / 2]
}

#[test]
#[ignore = "measures cost; run with --ignored --nocapture"]
fn an_adjustment_layer_costs_a_pass_and_a_transfer() {
    let renderer: &RenderDevice = match support::device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("adjustment_cost: no usable wgpu adapter: {error}");
            return;
        }
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = frame(40);
    let top = frame(90);
    fn layers<'a>(base: &'a [u8], top: &'a [u8]) -> Vec<CompositorLayer<'a>> {
        vec![
            CompositorLayer::Rgba(
                RgbaVideoLayer::new(WIDTH, HEIGHT, base)
                    .expect("base layer")
                    .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
                    .expect("base settings"),
            ),
            CompositorLayer::Rgba(
                RgbaVideoLayer::new(WIDTH, HEIGHT, top)
                    .expect("top layer")
                    .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
                    .expect("top settings"),
            ),
        ]
    }

    for _ in 0..3 {
        let _ = renderer.composite_layers(size, &layers(&base, &top));
    }

    let mut plain = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let readback = renderer
            .composite_layers(size, &layers(&base, &top))
            .expect("composite");
        std::hint::black_box(readback.pixels());
        plain.push(started.elapsed().as_secs_f64() * 1_000.0);
    }

    // The CPU shape: the same composite, plus a readback already paid for by
    // composite_layers, a grade over the pixels, and a re-upload to draw the rest.
    let mut cpu = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let readback = renderer
            .composite_layers(size, &layers(&base, &top))
            .expect("composite");
        let graded = or_render::process_visual_rgba_fully_graded(
            WIDTH,
            HEIGHT,
            readback.pixels(),
            &[],
            0,
            &[],
            or_render::RenderScale::UNITY,
            or_render::GradeControls {
                wheels: None,
                curves: None,
                lut: None,
            },
        )
        .expect("grade");
        // The re-upload the CPU shape cannot avoid before drawing over it: the
        // graded pixels go back through the same compositor that read them out.
        let upload = [CompositorLayer::Rgba(
            RgbaVideoLayer::new(WIDTH, HEIGHT, &graded)
                .expect("graded layer")
                .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
                .expect("graded settings"),
        )];
        let _ = renderer.composite_layers(size, &upload);
        std::hint::black_box(&graded);
        cpu.push(started.elapsed().as_secs_f64() * 1_000.0);
    }

    // Where the CPU shape's time actually goes. The delta above mixes three
    // things: the readback (already paid in `plain`), the grade itself, and the
    // re-upload plus a second composite. A design decision needs to know which.
    let pixels = renderer
        .composite_layers(size, &layers(&base, &top))
        .expect("composite");
    let mut grade_only = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let graded = or_render::process_visual_rgba_fully_graded(
            WIDTH,
            HEIGHT,
            pixels.pixels(),
            &[],
            0,
            &[],
            or_render::RenderScale::UNITY,
            or_render::GradeControls {
                wheels: None,
                curves: None,
                lut: None,
            },
        )
        .expect("grade");
        std::hint::black_box(&graded);
        grade_only.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    let graded_pixels = or_render::process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        pixels.pixels(),
        &[],
        0,
        &[],
        or_render::RenderScale::UNITY,
        or_render::GradeControls {
            wheels: None,
            curves: None,
            lut: None,
        },
    )
    .expect("grade");
    let single = [CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &graded_pixels)
            .expect("graded layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("graded settings"),
    )];
    for _ in 0..3 {
        let _ = renderer.composite_layers(size, &single);
    }
    let mut upload_only = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let readback = renderer.composite_layers(size, &single).expect("composite");
        std::hint::black_box(readback.pixels());
        upload_only.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    let plain_ms = median(plain);
    println!(
        "adjustment_cost: a bare 1080p grade over pixels costs {:.2} ms; one layer's \
         upload-plus-composite-plus-readback costs {:.2} ms",
        median(grade_only),
        median(upload_only)
    );
    let cpu_ms = median(cpu);
    println!(
        "adjustment_cost: {WIDTH}x{HEIGHT} plain {plain_ms:.2} ms, cpu backdrop {cpu_ms:.2} ms, \
         delta {:.2} ms per adjustment layer per frame",
        cpu_ms - plain_ms
    );
    println!(
        "adjustment_cost: a GPU pass would cost a second compose of the same stack, \
         measured at {plain_ms:.2} ms here"
    );
}

/// What a grade costs when the frame is already in hand.
///
/// The lane above measures the grade inside a composite's readback, so its
/// number mixes the transfer with the arithmetic. This one isolates the
/// arithmetic: the same call on a buffer that has already been read back, with
/// an empty stack and no grade controls, which must be close to a copy.
#[test]
#[ignore = "measures cost; run with --ignored --nocapture"]
fn a_grade_with_nothing_to_do_costs_about_a_copy() {
    let pixels = frame(30);
    let mut samples = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let graded = or_render::process_visual_rgba_fully_graded(
            WIDTH,
            HEIGHT,
            &pixels,
            &[],
            0,
            &[],
            or_render::RenderScale::UNITY,
            or_render::GradeControls {
                wheels: None,
                curves: None,
                lut: None,
            },
        )
        .expect("grade");
        std::hint::black_box(&graded);
        samples.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    println!(
        "adjustment_cost: an empty grade over a standing 1080p buffer costs {:.2} ms",
        median(samples)
    );
}

/// The shape that was actually shipped: a drawable grade stays on the device.
///
/// The lanes above price the two SHAPES — a backdrop through the host and a
/// backdrop on the device — on a stack with an EMPTY grade, where the host shape's
/// arithmetic is free and only the transfer shows. This lane prices a grade with
/// real effects in it, which is the case a person has on the timeline, and it reads
/// the difference between a boundary the device can draw and one it cannot (a mask,
/// here) inside one build.
#[test]
#[ignore = "measures cost; run with --ignored --nocapture"]
fn a_drawable_grade_stays_on_the_device_and_a_masked_one_does_not() {
    let renderer: &RenderDevice = match support::device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("adjustment_cost: no usable wgpu adapter: {error}");
            return;
        }
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = frame(40);
    static EFFECTS: [EffectReference; 3] = [
        EffectReference::Exposure { stops_milli: 300 },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
        EffectReference::Saturation {
            amount_milli: 1_300,
        },
    ];

    let stack = |mask: Option<Mask>| {
        let layers: Vec<CompositorLayer<'_>> = vec![
            CompositorLayer::Rgba(
                RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
                    .expect("base layer")
                    .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
                    .expect("base settings"),
            ),
            CompositorLayer::Adjustment(AdjustmentLayer {
                effects: &EFFECTS,
                bypassed: 0,
                grade: GradeControls {
                    wheels: None,
                    curves: None,
                    lut: None,
                },
                opacity: Opacity::OPAQUE,
                mask,
                scale: RenderScale::UNITY,
            }),
        ];
        layers
    };

    let device = stack(None);
    // Half the frame, so the boundary needs the host: the device pass has no mask
    // of its own and must not pretend one away.
    let host = stack(Some(Mask {
        width_basis_points: 5_000,
        ..Mask::default()
    }));
    // A mask makes the boundary undrawable on the device, so the pair is the same
    // grade reached two ways — and the difference is what the device path is worth.
    for _ in 0..3 {
        let _ = renderer.composite_layers(size, &device);
        let _ = renderer.composite_layers(size, &host);
    }

    let mut device_samples = Vec::new();
    let mut host_samples = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let readback = renderer.composite_layers(size, &device).expect("composite");
        std::hint::black_box(readback.pixels());
        device_samples.push(started.elapsed().as_secs_f64() * 1_000.0);

        let started = Instant::now();
        let readback = renderer.composite_layers(size, &host).expect("composite");
        std::hint::black_box(readback.pixels());
        host_samples.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    // The same stack with no boundary at all, which is the floor both shapes pay.
    let mut plain_samples = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        let readback = renderer
            .composite_layers(size, &device[..1])
            .expect("composite");
        std::hint::black_box(readback.pixels());
        plain_samples.push(started.elapsed().as_secs_f64() * 1_000.0);
    }
    let plain = median(plain_samples);
    println!(
        "adjustment_cost: one 1080p layer {plain:.2} ms; a three-effect grade on the device \
         {:.2} ms (delta {:.2}); the same grade through the host {:.2} ms (delta {:.2})",
        median(device_samples.clone()),
        median(device_samples) - plain,
        median(host_samples.clone()),
        median(host_samples) - plain
    );
}

/// What fusing adjacent boundaries is worth at 1080p.
///
/// The claim row 177 makes is narrow: two boundaries with nothing between them are one
/// per-pixel run, so they are drawn ONCE. The measurement holds the arithmetic fixed and
/// changes only how many passes it takes, and the knob is the shader's own capacity —
/// `MAX_GRADE_EFFECTS` is sixteen coefficients entries, so four boundaries of four
/// effects fit one pass while four of five do not.
///
/// A masked boundary is NOT the knob: a stack containing one the device cannot draw takes
/// the host route for the WHOLE stack, which is the refusal `composite_segmented_graded`
/// documents, so it would measure the host path rather than a split run.
#[test]
#[ignore = "cost lane: run with --ignored --nocapture"]
fn fused_boundaries_cost() {
    let Some((renderer, _paint)) = support::device().ok() else {
        println!("fused_boundaries_cost: no device");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let base = frame(40);

    // Four boundaries of four pointwise effects: sixteen coefficients entries, which is
    // exactly what the shader holds, so all four fold into one pass.
    fn per_boundary(five: bool) -> Vec<EffectReference> {
        let mut stack = vec![
            EffectReference::Exposure { stops_milli: 120 },
            EffectReference::Contrast {
                amount_milli: 1_080,
            },
            EffectReference::Saturation {
                amount_milli: 1_100,
            },
            EffectReference::Vibrance { amount_milli: 150 },
        ];
        if five {
            stack.push(EffectReference::HueRotate {
                degrees_milli: 3_000,
            });
        }
        stack
    }
    // Four boundaries of four effects are exactly the sixteen coefficients entries the
    // shader holds, so they fold into one pass; one more effect per boundary pushes the
    // union past the cap, and the run is drawn in two.
    let quarter = per_boundary(false);
    let fifth = per_boundary(true);

    let mut one_pass_layers: Vec<CompositorLayer<'_>> = Vec::with_capacity(5);
    let mut two_pass_layers: Vec<CompositorLayer<'_>> = Vec::with_capacity(5);
    for _ in 0..4 {
        one_pass_layers.push(CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &quarter,
            bypassed: 0,
            grade: GradeControls {
                wheels: None,
                curves: None,
                lut: None,
            },
            opacity: Opacity::OPAQUE,
            mask: None,
            scale: RenderScale::UNITY,
        }));
    }
    for _ in 0..4 {
        two_pass_layers.push(CompositorLayer::Adjustment(AdjustmentLayer {
            effects: &fifth,
            bypassed: 0,
            grade: GradeControls {
                wheels: None,
                curves: None,
                lut: None,
            },
            opacity: Opacity::OPAQUE,
            mask: None,
            scale: RenderScale::UNITY,
        }));
    }
    let base_layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("base layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("base settings"),
    );

    let mut one_run: Vec<CompositorLayer<'_>> = vec![base_layer];
    one_run.extend(one_pass_layers);
    let base_layer = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &base)
            .expect("base layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("base settings"),
    );
    let mut split_run: Vec<CompositorLayer<'_>> = vec![base_layer];
    split_run.extend(two_pass_layers);

    for _ in 0..3 {
        let _ = renderer.composite_layers(size, &one_run);
        let _ = renderer.composite_layers(size, &split_run);
    }

    RenderDevice::forget_graded_adjustments();
    let _ = renderer
        .composite_layers(size, &one_run)
        .expect("composite");
    let fused_passes = RenderDevice::grade_passes();
    let fused_boundaries = RenderDevice::graded_adjustments();
    RenderDevice::forget_graded_adjustments();
    let _ = renderer
        .composite_layers(size, &split_run)
        .expect("composite");
    let split_passes = RenderDevice::grade_passes();
    let split_boundaries = RenderDevice::graded_adjustments();

    let sample = |layers: &[CompositorLayer<'_>]| -> f64 {
        let mut samples = Vec::new();
        for _ in 0..20 {
            let started = Instant::now();
            let readback = renderer.composite_layers(size, layers).expect("composite");
            std::hint::black_box(readback.pixels());
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        median(samples)
    };
    let fused_ms = sample(&one_run);
    let split_ms = sample(&split_run);
    println!(
        "fused_boundaries_cost: {fused_boundaries} boundaries in {fused_passes} pass(es) cost \
         {fused_ms:.2} ms; {split_boundaries} boundaries in {split_passes} pass(es) cost \
         {split_ms:.2} ms (delta {:.2})",
        split_ms - fused_ms
    );
    assert!(fused_passes < split_passes, "the fused shape did not fuse");
}

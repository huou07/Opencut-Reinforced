//! Whether a CLIP'S own effect stack would gain from the device.
//!
//! The one half of the GPU effect path that is still host-side, and the reason is
//! structural: a decoded frame arrives as HOST pixels, not as a texture, so grading it
//! on the device means uploading the picture and reading it back — the 13.95 ms round
//! trip ADR 0021 declined to pay for a 4 ms blur.
//!
//! This lane measures that claim instead of repeating it. Measured 2026-11-29 at
//! 1920×1080 on the Debian host, over a picture holding structure in both axes:
//!
//! ```text
//! OR_CLIP_STACK host=10.330ms device=28.433ms roundtrip_floor=14.083ms delta=-18.103ms
//! ```
//!
//! The device loses by 18.1 ms, and the floor shows why: an upload plus a readback alone
//! costs 14.08 ms, which is already more than the whole host pass — so no arrangement of
//! effects on a decoded frame can pay for the trip. The lane stays as a NUMBER rather
//! than an argument, because the next person to propose moving a clip stack should have
//! to beat a measurement.

mod support;

use std::time::Instant;

use or_core::{Crop, EffectReference, Opacity, Transform};
use or_render::{RenderSize, RgbaVideoLayer, process_visual_rgba};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const WARMUP: usize = 3;
const RUNS: usize = 7;

fn picture(width: u32, height: u32) -> Vec<u8> {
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

/// The median of `RUNS` timings, in milliseconds.
fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[samples.len() / 2]
}

/// A blur alone, which is the effect the device is FASTEST at.
///
/// Chosen deliberately as the device's best case: if a single blur on a decoded frame
/// does not pay for the round trip, nothing in a clip's stack does.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn a_clip_stack_on_the_device_is_measured_against_the_host() {
    let Ok((device, _paint)) = support::device() else {
        println!("OR_CLIP_STACK device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = picture(WIDTH, HEIGHT);
    let effects = [EffectReference::GaussianBlur {
        radius_milli: 8_000,
    }];

    let on_host = {
        for _ in 0..WARMUP {
            let _ = process_visual_rgba(WIDTH, HEIGHT, &source, &effects, &[]);
        }
        let mut samples = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = process_visual_rgba(WIDTH, HEIGHT, &source, &effects, &[]);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        median(samples)
    };

    // The device path a clip stack would have to take: upload the decoded pixels, draw
    // the same effect on the device, read the result back as pixels.
    let on_device = {
        for _ in 0..WARMUP {
            let _ = device.render_blurred_rgba(WIDTH, HEIGHT, &source, 8);
        }
        let mut samples = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.render_blurred_rgba(WIDTH, HEIGHT, &source, 8);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        median(samples)
    };

    // And the floor any such path pays whatever it draws: one upload and one readback.
    let floor = {
        let layer = RgbaVideoLayer::new(WIDTH, HEIGHT, &source)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings");
        let mut samples = Vec::with_capacity(RUNS);
        for _ in 0..WARMUP {
            let _ =
                device.composite_layers(size, &[or_render::CompositorLayer::Rgba(layer.clone())]);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ =
                device.composite_layers(size, &[or_render::CompositorLayer::Rgba(layer.clone())]);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        median(samples)
    };

    println!(
        "OR_CLIP_STACK 1920x1080 host={on_host:.3}ms device={on_device:.3}ms \
         roundtrip_floor={floor:.3}ms delta={:.3}ms",
        on_host - on_device
    );
}

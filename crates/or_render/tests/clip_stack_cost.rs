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
//!
//! WHERE the floor goes was asked too (`the_round_trip_floor_is_split_into_its_two_halves`,
//! 2026-11-30): `whole=13.4ms before_wait=2.0ms wait_and_repack=11.3ms`. So the transfer
//! and the submit are 2 ms and the WAIT is 11, which means the only lever left on a
//! decoded frame is not moving bytes faster but having fewer frames to move — and that is
//! an argument about what the pipeline feeds the device, not about the readback code. A
//! single-copy repack for tight rows was written, measured as buying nothing, and removed.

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
            let _ = device.composite_layers(size, &[or_render::CompositorLayer::Rgba(layer)]);
        }
        for _ in 0..RUNS {
            let started = Instant::now();
            let _ = device.composite_layers(size, &[or_render::CompositorLayer::Rgba(layer)]);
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

/// Where the round-trip floor actually goes.
///
/// The floor is the whole argument for keeping a clip's stack on the host, so it is worth
/// knowing whether it is the GPU transfer or the repack that costs. `nv12_upload_cost`
/// already shows the upload is small, which leaves the readback; this splits the readback
/// into the wait for the submission and the repack that follows it.
#[test]
#[ignore = "a measurement lane; run in --release with --ignored --nocapture"]
fn the_round_trip_floor_is_split_into_its_two_halves() {
    let Ok((device, _paint)) = support::device() else {
        println!("OR_FLOOR device=absent");
        return;
    };
    let size = RenderSize::new(WIDTH, HEIGHT).expect("size");
    let source = picture(WIDTH, HEIGHT);
    let layer = RgbaVideoLayer::new(WIDTH, HEIGHT, &source)
        .expect("layer")
        .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
        .expect("settings");

    // The queued form: `begin` submits and hands back a pending readback whose `resolve`
    // waits. Timing them separately says which half a change would have to move.
    for _ in 0..WARMUP {
        let _ = device.composite_layers(size, &[or_render::CompositorLayer::Rgba(layer)]);
    }
    let mut whole = Vec::with_capacity(RUNS);
    let mut waits = Vec::with_capacity(RUNS);
    let mut repacks = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let started = Instant::now();
        let pending = device
            .composite_layers_pending(
                size,
                &[or_render::CompositorLayer::Rgba(layer)],
                or_render::SyntheticColor::TRANSPARENT,
            )
            .expect("pending");
        let after_submit = started.elapsed().as_secs_f64() * 1_000.0;
        let bytes = pending.resolve().expect("resolved");
        let total = started.elapsed().as_secs_f64() * 1_000.0;
        assert_eq!(bytes.len(), (WIDTH * HEIGHT * 4) as usize);
        waits.push(total - after_submit);
        repacks.push(after_submit);
        whole.push(total);
    }
    println!(
        "OR_FLOOR 1920x1080 whole={:.3}ms before_wait={:.3}ms wait_and_repack={:.3}ms",
        median(whole),
        median(repacks),
        median(waits)
    );
}

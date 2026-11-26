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

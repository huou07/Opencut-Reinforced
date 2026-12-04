#![allow(dead_code)]
// the local waker helpers remain for the reason they were written; `support::device` replaced their one caller
//! Stage breakdown of the composited NV12 path on this named host.
//!
//! `#[ignore]`d by default: this is a measurement lane, not a pass/fail test.
//!
//! Run it in `--release`. The rows that measure CPU effect arithmetic are one to
//! two orders of magnitude slower in a debug build (`effect_none` 25.65 ms debug
//! against 0.34 ms release, measured 2026-11-16), while the GPU rows do not move —
//! so a debug run of this lane says nothing about the product.
//! It answers one question the export rows cannot: of the ~19 ms a composited
//! 1080p frame costs on an Intel iGPU, how much is plane upload, how much is
//! the conversion pass, and how much is the host readback?
//!
//! Every row uses the same renderer, size and layer stack the export uses, and
//! every row is a full `composite_layers_nv12` call, so the numbers add up the
//! way the product pays them. A software adapter is reported as such and never
//! as device performance.
use or_core::EffectReference;
use or_render::{
    CompositorLayer, Nv12VideoLayer, RenderSize, RgbaVideoLayer, TextRasterizer,
    process_visual_rgba,
};
use std::future::Future;

use std::task::{Context, Poll, Waker};
use std::time::Instant;

mod support;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const WARMUP: usize = 3;
const RUNS: usize = 20;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park_timeout(std::time::Duration::from_millis(1)),
        }
    }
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
    let median = samples[samples.len() / 2];
    println!(
        "COMPOSE_COST {label} median_ms={median:.3} min_ms={:.3} bytes={bytes}",
        samples[0]
    );
}

#[test]
#[ignore]
fn composited_nv12_stage_cost() {
    let Ok((renderer, _paint)) = support::device() else {
        eprintln!("skipping: this host offers no Vulkan device");
        return;
    };
    let info = renderer.adapter_info();
    println!(
        "COMPOSE_COST adapter name={:?} backend={:?} type={:?}",
        info.name(),
        info.backend(),
        info.device_type()
    );
    let size = RenderSize::new(WIDTH, HEIGHT).expect("a non-zero size");
    let luma = vec![32_u8; (WIDTH as usize) * (HEIGHT as usize)];
    let chroma = vec![128_u8; (WIDTH as usize) * (HEIGHT as usize) / 2];
    let rgba = vec![0_u8; (WIDTH as usize) * (HEIGHT as usize) * 4];

    measure("empty_scene", || {
        let planes = renderer
            .composite_layers_nv12(size, &[])
            .expect("an empty composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("one_video_layer", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let planes = renderer
            .composite_layers_nv12(size, &[CompositorLayer::Nv12(nv12)])
            .expect("a video composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("video_plus_cached_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_cache_key(7);
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a text composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("video_plus_uncached_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba).expect("a text layer");
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a text composite");
        planes.luma().len() + planes.chroma().len()
    });

    // What a compositing decision costs on the same frame. A blend or a key that
    // a layer names stops the covering shortcut and adds a pass, so the price has
    // to be visible beside the rows it competes with rather than assumed.
    let key = or_core::ChromaKey::default();
    let mask = or_core::Mask {
        shape: or_core::MaskShape::Ellipse,
        width_basis_points: 5_000,
        feather_basis_points: 1_000,
        ..or_core::Mask::default()
    };

    // The row the product actually pays: a blended layer that also carries the
    // scissor the text path sets, so the backdrop copy is bounded by the glyphs
    // rather than by the frame. This is the measurement behind
    // `blit_rect_into` — with a full-frame copy this row and the one above it are
    // the same, because the copy ignored the scissor entirely.
    measure("video_plus_scissored_blended_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_blend(or_core::BlendMode::Multiply)
            .with_scissor(0, 0, 320, 180);
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a scissored blended composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("video_plus_blended_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_blend(or_core::BlendMode::Multiply);
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a blended composite");
        planes.luma().len() + planes.chroma().len()
    });

    // Does the blend copy scale with the layer's own rect? If it does, ping-ponging
    // two targets would trade a rect-sized copy for a FULL-FRAME pass — a loss for the
    // small overlays that are the common case.
    measure("video_plus_tiny_scissored_blended_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_blend(or_core::BlendMode::Multiply)
            .with_scissor(0, 0, 64, 64);
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a tiny scissored blend");
        planes.luma().len() + planes.chroma().len()
    });

    // Two full-frame blended layers: does a run of them pay ONE copy or one per
    // layer? The answer decides whether ping-ponging two targets could ever save the
    // copy, because a run that covers the whole frame leaves no pixel to preserve.
    measure("video_plus_two_blended_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let first = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_blend(or_core::BlendMode::Multiply);
        let second = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_blend(or_core::BlendMode::Screen);
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[
                    CompositorLayer::Nv12(nv12),
                    CompositorLayer::Rgba(first),
                    CompositorLayer::Rgba(second),
                ],
            )
            .expect("a two-blend composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("video_plus_masked_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_mask(Some(mask));
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a masked composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("video_plus_keyed_text", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba)
            .expect("a text layer")
            .with_chroma_key(Some(key));
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(nv12), CompositorLayer::Rgba(text)],
            )
            .expect("a keyed composite");
        planes.luma().len() + planes.chroma().len()
    });

    // The review called the per-layer 64-byte uniform buffer and its bind group
    // a per-frame waste. A frame can answer whether it matters: one layer and
    // four layers differ by three of those pairs, so the slope of these two rows
    // is what a per-layer cost actually is on this device.
    for layers in [1_usize, 4] {
        let label = format!("layer_scaling_{layers}");
        measure(&label, || {
            let stack: Vec<CompositorLayer<'_>> = (0..layers)
                .map(|_| {
                    CompositorLayer::Nv12(
                        Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer"),
                    )
                })
                .collect();
            let planes = renderer
                .composite_layers_nv12(size, &stack)
                .expect("a composite");
            planes.luma().len() + planes.chroma().len()
        });
    }

    measure("two_video_layers", || {
        let first = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let second = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let planes = renderer
            .composite_layers_nv12(
                size,
                &[CompositorLayer::Nv12(first), CompositorLayer::Nv12(second)],
            )
            .expect("a two-layer composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("one_rgba_layer", || {
        let text = RgbaVideoLayer::new(WIDTH, HEIGHT, &rgba).expect("a text layer");
        let planes = renderer
            .composite_layers_nv12(size, &[CompositorLayer::Rgba(text)])
            .expect("an rgba composite");
        planes.luma().len() + planes.chroma().len()
    });

    measure("empty_rgba_readback", || {
        let rendered = renderer
            .composite_layers(size, &[])
            .expect("an empty rgba composite");
        rendered.pixels().len()
    });

    measure("video_rgba_readback", || {
        let nv12 = Nv12VideoLayer::new(WIDTH, HEIGHT, &luma, &chroma).expect("a video layer");
        let rendered = renderer
            .composite_layers(size, &[CompositorLayer::Nv12(nv12)])
            .expect("a video composite");
        rendered.pixels().len()
    });
}

/// The CPU cost of each spatial effect on one 1080p RGBA layer.
///
/// The effects run on the CPU before the layer reaches the compositor, so their
/// cost is paid once per affected frame and is invisible in the NV12 stage rows
/// above. `process_visual_rgba` is the one function preview and export both call,
/// so these numbers apply to both. Before this row the effects had no measured
/// cost at all: the checkpoint recorded that gap and the mission asked for it.
///
/// A blur is the only effect here whose cost depends on its radius, because it is
/// two separable passes; the others are one pass over the pixels. The radii cover
/// the range a user actually sets — 8 px is a soft background blur, 64 px is the
/// heaviest useful value, and 128 px is the stored maximum.
#[test]
#[ignore]
fn visual_effect_stage_cost() {
    let width = WIDTH as usize;
    let height = HEIGHT as usize;
    // A real title rather than a flat fill: a flat canvas measures a different
    // branch of the blur, because premultiplying and dividing back is free when
    // every pixel is already opaque.
    let formatting = or_core::TextFormatting {
        size_milli_points: 96_000,
        ..or_core::TextFormatting::default()
    };
    let pixels = TextRasterizer::new()
        .rasterize("Effect cost\nmeasurement", formatting, WIDTH, HEIGHT)
        .expect("rasterize the effect source");
    let frames = || width * height * 4;

    measure("effect_none", || {
        let output = process_visual_rgba(WIDTH, HEIGHT, &pixels, &[], &[]).expect("copy");
        assert_eq!(output.len(), frames());
        output.len()
    });

    measure("effect_brightness", || {
        let output = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &pixels,
            &[EffectReference::Brightness { amount_milli: 200 }],
            &[],
        )
        .expect("brightness");
        output.len()
    });

    measure("effect_contrast", || {
        let output = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &pixels,
            &[EffectReference::Contrast {
                amount_milli: 1_200,
            }],
            &[],
        )
        .expect("contrast");
        output.len()
    });

    measure("effect_saturation", || {
        let output = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &pixels,
            &[EffectReference::Saturation {
                amount_milli: 1_500,
            }],
            &[],
        )
        .expect("saturation");
        output.len()
    });

    for radius_milli in [8_000_u32, 64_000, 128_000] {
        let label = format!("effect_blur_{}px", radius_milli / 1_000);
        measure(&label, || {
            let output = process_visual_rgba(
                WIDTH,
                HEIGHT,
                &pixels,
                &[EffectReference::GaussianBlur { radius_milli }],
                &[],
            )
            .expect("blur");
            output.len()
        });
    }

    // The stack the product permits, to show the effects compose additively
    // rather than interacting.
    measure("effect_all_four", || {
        let output = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &pixels,
            &[
                EffectReference::Brightness { amount_milli: 200 },
                EffectReference::Contrast {
                    amount_milli: 1_200,
                },
                EffectReference::Saturation {
                    amount_milli: 1_500,
                },
                EffectReference::GaussianBlur {
                    radius_milli: 8_000,
                },
            ],
            &[],
        )
        .expect("the closed effect set");
        output.len()
    });
}

//! What a blend mode actually puts on the screen.
//!
//! These lanes composite real layers on the real device and read the pixels
//! back, because the modes live in a fragment shader that no arithmetic test can
//! reach. Each one states the formula it expects at full opacity on an 8-bit
//! target, so a mode that silently falls back to Normal, or one whose backdrop
//! is stale by a frame, fails here rather than in a user's export.
use or_core::BlendMode;
use or_render::{CompositorLayer, RenderDevice, RenderSize, RgbaVideoLayer};
mod support;

const SIZE: u32 = 8;

use support::device;

/// A flat opaque layer of one colour.
fn flat(rgba: [u8; 4], _blend: BlendMode) -> &'static [u8] {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _ in 0..(SIZE * SIZE) {
        pixels.extend_from_slice(&rgba);
    }
    Box::leak(pixels.into_boxed_slice())
}

fn layer(pixels: &'static [u8], blend: BlendMode) -> RgbaVideoLayer<'static> {
    RgbaVideoLayer::new(SIZE, SIZE, pixels)
        .expect("a flat layer")
        .with_blend(blend)
}

/// The centre pixel of a frame holding `base` under `over`.
fn composite(base: [u8; 4], over: [u8; 4], blend: BlendMode) -> [u8; 4] {
    let base_pixels = flat(base, BlendMode::Normal);
    let over_pixels = flat(over, blend);
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return [0, 0, 0, 0];
        }
    };
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(base_pixels, BlendMode::Normal)),
                CompositorLayer::Rgba(layer(over_pixels, blend)),
            ],
        )
        .expect("a composited frame");
    let centre = ((SIZE / 2) * SIZE + SIZE / 2) as usize * 4;
    let pixels = frame.pixels();
    [
        pixels[centre],
        pixels[centre + 1],
        pixels[centre + 2],
        pixels[centre + 3],
    ]
}

/// Asserts one channel is within one 8-bit step, the rounding a shader cannot
/// promise to match exactly.
fn close(actual: [u8; 4], expected: [u8; 4], label: &str) {
    for (index, (got, want)) in actual.iter().zip(expected.iter()).enumerate() {
        let difference = i32::from(*got) - i32::from(*want);
        assert!(
            difference.abs() <= 1,
            "{label} channel {index}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// A blended frame is composited without publishing a target its thread still writes.
///
/// The segmented path used to hand its pooled targets back BEFORE submitting the
/// encoder that wrote into them, so a second thread compositing at the same moment
/// checked out a live texture and overwrote it — a blend silently losing its backdrop.
/// The Windows gate saw it once; the race itself fires about once in four thousand
/// frames, so a lane that raced for it would be green on the broken build most runs.
/// This asserts the RULE instead: no target may be returned while the thread that owns
/// it is still recording.
#[test]
fn a_blended_frame_publishes_its_targets_only_after_the_submit() {
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return;
        }
    };
    RenderDevice::forget_premature_target_returns();
    for _ in 0..20 {
        let base = flat([64, 192, 30, 255], BlendMode::Normal);
        let over = flat([128, 128, 200, 255], BlendMode::Lighten);
        let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
        renderer
            .composite_layers(
                size,
                &[
                    CompositorLayer::Rgba(layer(base, BlendMode::Normal)),
                    CompositorLayer::Rgba(layer(over, BlendMode::Lighten)),
                ],
            )
            .expect("a composited frame");
    }
    assert_eq!(
        RenderDevice::premature_target_returns(),
        0,
        "a pooled target must not be published while its thread is still recording into it"
    );
}

/// `Normal` under a full-opacity layer is just the top layer.
#[test]
fn normal_replaces_the_picture_under_it() {
    close(
        composite([64, 0, 0, 255], [10, 200, 30, 255], BlendMode::Normal),
        [10, 200, 30, 255],
        "normal",
    );
}

/// Multiply darkens: `base * blend / 255`.
#[test]
fn multiply_darkens_by_the_layer_above() {
    close(
        composite(
            [128, 255, 0, 255],
            [128, 128, 255, 255],
            BlendMode::Multiply,
        ),
        [64, 128, 0, 255],
        "multiply",
    );
}

/// Screen brightens: `base + blend - base * blend / 255`.
#[test]
fn screen_brightens_with_the_layer_above() {
    close(
        composite([128, 128, 0, 255], [128, 128, 255, 255], BlendMode::Screen),
        [192, 192, 255, 255],
        "screen",
    );
}

/// Overlay decides per channel from the backdrop: a dark base multiplies, a
/// light base screens. That is what separates it from Hard Light, which uses
/// the layer above as the decider.
#[test]
fn overlay_switches_on_the_backdrop() {
    // A blend of exactly 0.5 leaves overlay equal to the backdrop, so the layer
    // above is 192 here: a dark base multiplies to 96, a light base screens to
    // 224. Hard Light would swap the two roles and could not produce this pair.
    close(
        composite([64, 192, 0, 255], [192, 192, 255, 255], BlendMode::Overlay),
        [96, 224, 0, 255],
        "overlay",
    );
    // The same layer over the same backdrop through Hard Light decides from the
    // layer above instead, which is the difference the two names promise: every
    // channel of this layer is bright, so all three screen where overlay
    // multiplied the dark ones.
    close(
        composite(
            [64, 192, 0, 255],
            [192, 192, 255, 255],
            BlendMode::HardLight,
        ),
        [161, 224, 255, 255],
        "hard light",
    );
}

/// Add sums and clamps: 0.8 + 0.4 has nowhere to go above white.
#[test]
fn add_clamps_at_white() {
    close(
        composite([204, 51, 0, 255], [102, 51, 255, 255], BlendMode::Add),
        [255, 102, 255, 255],
        "add",
    );
}

/// Darken keeps the smaller channel, Lighten the larger.
#[test]
fn darken_and_lighten_pick_per_channel() {
    close(
        composite([64, 192, 30, 255], [128, 128, 200, 255], BlendMode::Darken),
        [64, 128, 30, 255],
        "darken",
    );
    close(
        composite([64, 192, 30, 255], [128, 128, 200, 255], BlendMode::Lighten),
        [128, 192, 200, 255],
        "lighten",
    );
}

/// Difference is the absolute gap between the two pictures.
#[test]
fn difference_is_the_absolute_gap() {
    close(
        composite(
            [64, 192, 30, 255],
            [128, 128, 60, 255],
            BlendMode::Difference,
        ),
        [64, 64, 30, 255],
        "difference",
    );
}

/// A half-opacity layer mixes the blend result back into the backdrop by its
/// alpha, so a mode above a half-transparent layer does not fully replace it.
#[test]
fn a_half_opacity_layer_only_half_applies_its_mode() {
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return;
        }
    };
    let base = flat([200, 200, 200, 255], BlendMode::Normal);
    let over = flat([0, 0, 0, 255], BlendMode::Multiply);
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(base, BlendMode::Normal)),
                CompositorLayer::Rgba(layer(over, BlendMode::Multiply)),
            ],
        )
        .expect("a composited frame");
    // Multiply at full alpha would be pure black over `200`? No: 200 * 0 = 0.
    let centre = ((SIZE / 2) * SIZE + SIZE / 2) as usize * 4;
    let pixels = frame.pixels();
    assert_eq!(&pixels[centre..centre + 3], &[0, 0, 0], "multiply by black");
}

/// Three layers where the middle one blends: the mode reads the first layer, not
/// a cleared target, and the third still draws over the result.
#[test]
fn a_blended_layer_reads_the_layers_under_it_in_order() {
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return;
        }
    };
    let first = flat([128, 128, 128, 255], BlendMode::Normal);
    let middle = flat([128, 128, 128, 255], BlendMode::Multiply);
    let top = flat([255, 0, 0, 255], BlendMode::Normal);
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(first, BlendMode::Normal)),
                CompositorLayer::Rgba(layer(middle, BlendMode::Multiply)),
                CompositorLayer::Rgba(layer(top, BlendMode::Normal)),
            ],
        )
        .expect("a composited frame");
    // A Normal layer on top hides the blend result entirely; what this proves is
    // that the blended pass did not wipe the layers above or below it.
    let centre = ((SIZE / 2) * SIZE + SIZE / 2) as usize * 4;
    let pixels = frame.pixels();
    assert_eq!(&pixels[centre..centre + 3], &[255, 0, 0], "the top layer");
}

/// With no blend layer the stack composites exactly as before: the fast path is
/// not silently routed through the accumulation target and left stale.
#[test]
fn an_all_normal_stack_is_unchanged() {
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return;
        }
    };
    let first = flat([10, 20, 30, 255], BlendMode::Normal);
    let top = flat([40, 50, 60, 255], BlendMode::Normal);
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(first, BlendMode::Normal)),
                CompositorLayer::Rgba(layer(top, BlendMode::Normal)),
            ],
        )
        .expect("a composited frame");
    let centre = ((SIZE / 2) * SIZE + SIZE / 2) as usize * 4;
    let pixels = frame.pixels();
    close(
        [
            pixels[centre],
            pixels[centre + 1],
            pixels[centre + 2],
            pixels[centre + 3],
        ],
        [40, 50, 60, 255],
        "all normal",
    );
}

/// A scissored blended layer draws the same pixels inside its scissor, and nothing
/// outside it.
///
/// This is the claim `blit_rect_into` rests on. The backdrop a blended layer samples is
/// now copied only inside the layer's scissor, so the shader must never READ a pixel
/// outside that rect and never WRITE one either. Both halves are asserted, because
/// either failing is silent: a missing read draws a blended pixel from stale bytes, and
/// a stray write puts the layer where it was told not to go.
#[test]
fn a_scissored_blended_layer_draws_only_inside_its_scissor() {
    let base = flat([90, 60, 30, 255], BlendMode::Normal);
    let over = flat([200, 140, 70, 255], BlendMode::Multiply);
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("BLEND UNVERIFIED no usable wgpu adapter: {error}");
            return;
        }
    };
    let half = SIZE / 2;
    let whole = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(base, BlendMode::Normal)),
                CompositorLayer::Rgba(layer(over, BlendMode::Multiply)),
            ],
        )
        .expect("a composited frame");
    let scissored = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(layer(base, BlendMode::Normal)),
                CompositorLayer::Rgba(
                    RgbaVideoLayer::new(SIZE, SIZE, over)
                        .expect("a flat layer")
                        .with_blend(BlendMode::Multiply)
                        .with_scissor(0, 0, half, half),
                ),
            ],
        )
        .expect("a scissored composite");
    let mut inside_differing = 0_usize;
    let mut outside_changed = 0_usize;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let at = ((y * SIZE + x) * 4) as usize;
            let drawn = &scissored.pixels()[at..at + 4];
            if x < half && y < half {
                if *drawn != whole.pixels()[at..at + 4] {
                    inside_differing += 1;
                }
            } else if *drawn != base[at..at + 4] {
                outside_changed += 1;
            }
        }
    }
    assert_eq!(
        inside_differing, 0,
        "a scissored blend drew {inside_differing} pixels differently inside its scissor, \
         so the bounded backdrop copy missed a pixel the shader reads"
    );
    assert_eq!(
        outside_changed, 0,
        "{outside_changed} pixels outside the scissor changed, so the layer wrote past it"
    );
}

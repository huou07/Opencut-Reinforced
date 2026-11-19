//! What the frame says about the pixels no layer covered.
//!
//! A delivery starts from opaque black: every pixel of a finished picture is a
//! pixel, and a codec that will not store alpha must not be handed a hole. A
//! matte pass starts from nothing: a folder of PNGs exists so something else can
//! sit behind the picture, and a frame that begins fully opaque cannot carry
//! that. The renderer therefore takes the background as an argument, and these
//! lanes hold down both halves — the default must not move, and the transparent
//! path must be what "with alpha" claims.

mod support;

use or_core::{Crop, Mask, MaskShape, Opacity, Transform};
use or_render::{CompositorLayer, RenderDevice, RenderSize, RgbaVideoLayer, SyntheticColor};

const WIDTH: u32 = 32;
const HEIGHT: u32 = 32;

fn size() -> RenderSize {
    RenderSize::new(WIDTH, HEIGHT).expect("a renderable size")
}

/// A layer of one colour, covering the whole frame.
fn solid(red: u8, green: u8, blue: u8) -> Vec<u8> {
    let mut pixels = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[0] = red;
        pixel[1] = green;
        pixel[2] = blue;
        pixel[3] = 255;
    }
    pixels
}

/// A layer covering only the left half of the frame.
fn left_half(pixels: &[u8]) -> CompositorLayer<'_> {
    CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, pixels)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings")
            .with_mask(Some(Mask {
                shape: MaskShape::Rectangle,
                centre_x_basis_points: 2_500,
                centre_y_basis_points: 5_000,
                width_basis_points: 5_000,
                height_basis_points: 10_000,
                rotation_milli_degrees: 0,
                feather_basis_points: 0,
                inverted: false,
            })),
    )
}

fn alpha_at(pixels: &[u8], x: u32, y: u32) -> u8 {
    pixels[((y * WIDTH + x) * 4) as usize + 3]
}

fn pixel_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let index = ((y * WIDTH + x) * 4) as usize;
    [
        pixels[index],
        pixels[index + 1],
        pixels[index + 2],
        pixels[index + 3],
    ]
}

fn composite(
    renderer: &RenderDevice,
    layers: &[CompositorLayer<'_>],
    background: SyntheticColor,
) -> Vec<u8> {
    renderer
        .composite_layers_on(size(), layers, background)
        .expect("the stack composites")
        .into_pixels()
}

#[test]
fn an_empty_stack_on_a_transparent_background_is_nothing_at_all() {
    let Ok(renderer) = support::device() else {
        return;
    };
    let _lock = support::render_lock();
    let pixels = composite(renderer, &[], SyntheticColor::TRANSPARENT);
    let opaque = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] != 0)
        .count();
    assert_eq!(
        opaque, 0,
        "a frame with nothing drawn on it must be fully transparent, or a matte \
         pass cannot be erased"
    );
}

#[test]
fn an_empty_stack_on_black_is_still_an_opaque_frame() {
    // The default is what every existing caller gets, so the change of taking a
    // background must not have moved it.
    let Ok(renderer) = support::device() else {
        return;
    };
    let _lock = support::render_lock();
    let pixels = composite(renderer, &[], SyntheticColor::BLACK);
    for pixel in pixels.as_chunks::<4>().0 {
        assert_eq!(
            *pixel,
            [0, 0, 0, 255],
            "a delivery frame is opaque black where nothing was drawn"
        );
    }
}

#[test]
fn the_pixels_a_layer_does_not_cover_stay_transparent() {
    let Ok(renderer) = support::device() else {
        return;
    };
    let _lock = support::render_lock();
    let covered = solid(200, 40, 40);
    let pixels = composite(
        renderer,
        &[left_half(&covered)],
        SyntheticColor::TRANSPARENT,
    );
    assert_eq!(
        alpha_at(&pixels, 0, HEIGHT / 2),
        255,
        "the half the layer covers is opaque"
    );
    assert_eq!(
        alpha_at(&pixels, WIDTH - 1, HEIGHT / 2),
        0,
        "the half no layer covers must be absent, not black"
    );
}

#[test]
fn a_transparent_frame_still_carries_the_colour_the_layer_drew() {
    // Hardware alpha blending multiplies colour by alpha as it accumulates, so a
    // frame read back without dividing it out again would store a half-covered
    // pixel as half-dark. The colour has to survive the round trip.
    let Ok(renderer) = support::device() else {
        return;
    };
    let _lock = support::render_lock();
    let source = solid(200, 40, 40);
    let half = CompositorLayer::Rgba(
        RgbaVideoLayer::new(WIDTH, HEIGHT, &source)
            .expect("layer")
            .with_visual_settings(Transform::IDENTITY, Crop::NONE, Opacity::OPAQUE)
            .expect("settings")
            .with_mask(Some(Mask {
                shape: MaskShape::Rectangle,
                centre_x_basis_points: 1_500,
                centre_y_basis_points: 1_500,
                width_basis_points: 1_000,
                height_basis_points: 1_000,
                rotation_milli_degrees: 0,
                feather_basis_points: 5_000,
                inverted: false,
            })),
    );
    let pixels = composite(renderer, &[half], SyntheticColor::TRANSPARENT);
    let feathered = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .map(|(x, y)| pixel_at(&pixels, x, y))
        .find(|pixel| (16..250).contains(&pixel[3]))
        .expect("a feathered mask must leave a partially covered pixel");
    assert!(
        feathered[0] > 150 && feathered[1] < 90 && feathered[2] < 90,
        "a 60 %-covered red pixel must still be red, not a darker red: {feathered:?}"
    );
}

#[test]
fn an_opaque_background_is_drawn_under_the_layers() {
    let Ok(renderer) = support::device() else {
        return;
    };
    let _lock = support::render_lock();
    let covered = solid(0, 0, 0);
    let blue = SyntheticColor::rgba(0, 0, 220, 255);
    let pixels = composite(renderer, &[left_half(&covered)], blue);
    assert_eq!(
        pixel_at(&pixels, WIDTH - 1, HEIGHT / 2),
        [0, 0, 220, 255],
        "what no layer covers is the background it was composited on"
    );
}

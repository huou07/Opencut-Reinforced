//! Where a pinned layer actually lands.
//!
//! A corner pin is the one layer setting a reader cannot verify by looking at a
//! still: the numbers in the inspector are positions on the *source*, and every
//! one of them is meant to end up somewhere else on the canvas. These lanes
//! composite a flat layer on the real device and read pixels back, because a pin
//! that silently applies nothing looks exactly like a pin that works in a
//! screenshot of the panel.
use or_core::{Corner, CornerPin};
use or_render::{CompositorLayer, RenderSize, RgbaVideoLayer};
mod support;

const SIZE: u32 = 32;

use support::device;

/// A flat opaque layer of one colour, held for the life of the process.
fn flat(rgba: [u8; 4]) -> RgbaVideoLayer<'static> {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _ in 0..(SIZE * SIZE) {
        pixels.extend_from_slice(&rgba);
    }
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    RgbaVideoLayer::new(SIZE, SIZE, leaked).expect("a flat layer")
}

/// Composites a pinned red layer above a blue base and reports the pixel at
/// `(x, y)`. The base makes a covered pixel obviously different from an
/// uncovered one.
fn pinned_pixel(pin: CornerPin, x: u32, y: u32) -> [u8; 4] {
    let renderer = match device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("CORNER PIN UNVERIFIED no usable wgpu adapter: {error}");
            return [0, 0, 0, 0];
        }
    };
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(flat([0, 0, 255, 255])),
                CompositorLayer::Rgba(flat([255, 0, 0, 255]).with_corner_pin(Some(pin))),
            ],
        )
        .expect("a composited frame");
    let index = ((y * SIZE + x) as usize) * 4;
    let pixels = frame.pixels();
    [
        pixels[index],
        pixels[index + 1],
        pixels[index + 2],
        pixels[index + 3],
    ]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A pin whose top edge is half as wide as the layer and centred, so the shape
/// is a trapezoid narrowing upwards.
fn narrowing_top_edge() -> CornerPin {
    CornerPin {
        top_left: Corner::new(2_500, 0),
        top_right: Corner::new(7_500, 0),
        ..CornerPin::IDENTITY
    }
}

/// The identity pin is the picture as shot, corners included.
#[test]
fn an_identity_pin_leaves_the_picture_where_it_was() {
    let identity = CornerPin::IDENTITY;
    assert!(identity.is_identity());
    assert!(identity.is_valid());
    assert_eq!(
        identity.homography(),
        Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0])
    );
    for (x, y) in [
        (0, 0),
        (SIZE - 1, 0),
        (0, SIZE - 1),
        (SIZE - 1, SIZE - 1),
        (16, 16),
    ] {
        assert_eq!(pinned_pixel(identity, x, y), RED, "at ({x}, {y})");
    }
}

/// A trapezoid really is one: the narrowed edge stops short of the canvas and
/// the edge the pin left alone still reaches it.
#[test]
fn a_trapezoid_narrows_the_far_edge_and_keeps_the_near_one() {
    let pin = narrowing_top_edge();
    assert!(pin.is_valid());
    // The top edge now spans the middle half of the canvas, so both top corners
    // show the base and the top centre is still the layer.
    assert_eq!(pinned_pixel(pin, 2, 1), BLUE, "top left is cut away");
    assert_eq!(pinned_pixel(pin, 29, 1), BLUE, "top right is cut away");
    assert_eq!(
        pinned_pixel(pin, 16, 1),
        RED,
        "top centre is still the layer"
    );
    // The bottom edge was not touched, so the whole row is the layer.
    assert_eq!(pinned_pixel(pin, 2, 30), RED, "bottom left is untouched");
    assert_eq!(pinned_pixel(pin, 29, 30), RED, "bottom right is untouched");
    assert_eq!(pinned_pixel(pin, 16, 30), RED, "bottom centre is untouched");
}

/// A pin that only moves one corner warps in both axes, which is the property
/// that separates a perspective from the affine transforms the layer already
/// had.
#[test]
fn one_moved_corner_slants_the_edge_it_belongs_to() {
    // Only the bottom-left corner moves, right and up. The left edge becomes a
    // diagonal: the top of that edge stays put and the bottom of it moves in.
    let pin = CornerPin {
        bottom_left: Corner::new(2_500, 7_500),
        ..CornerPin::IDENTITY
    };
    assert!(pin.is_valid());
    assert_eq!(
        pinned_pixel(pin, 0, 0),
        RED,
        "the top of the left edge held"
    );
    assert_eq!(pinned_pixel(pin, 0, 30), BLUE, "the bottom of it moved in");
    // The right edge was not touched, so it still reaches the canvas.
    assert_eq!(pinned_pixel(pin, 29, 30), RED, "the right edge held");
}

/// A pin the core refuses is not drawn as a guess. The file validator rejects it
/// on load, and the renderer falls back to the picture as shot rather than to a
/// divide by zero.
#[test]
fn a_pin_that_cannot_be_solved_falls_back_to_the_unpinned_picture() {
    // Three corners on one line: the solve has no projective answer.
    let collapsed = CornerPin {
        top_right: Corner::new(5_000, 0),
        bottom_right: Corner::new(10_000, 0),
        ..CornerPin::IDENTITY
    };
    assert!(!collapsed.is_valid());
    assert_eq!(collapsed.homography(), None);
    assert_eq!(
        pinned_pixel(collapsed, 1, 1),
        RED,
        "drawn as shot, not blank"
    );
    assert_eq!(
        pinned_pixel(collapsed, 30, 30),
        RED,
        "drawn as shot, not blank"
    );
}

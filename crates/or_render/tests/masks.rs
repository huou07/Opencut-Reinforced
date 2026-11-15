//! What a mask actually hides.
//!
//! A mask decides the alpha a layer paints with, so it is the other half of
//! compositing: a blend mode says *how* two pictures combine, a mask says *where*
//! the top one exists at all. These lanes composite a flat layer on the real
//! device and read pixels back at the centre and the corners, because a mask
//! that silently applies nothing — or applies the whole layer away — looks the
//! same in the inspector.
use or_core::{Mask, MaskShape};
use or_render::{CompositorLayer, RenderDevice, RenderSize, RgbaVideoLayer};
use std::future::Future;
use std::task::{Context, Poll, Waker};

const SIZE: u32 = 32;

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

/// A flat opaque layer of one colour, held for the life of the process.
fn flat(rgba: [u8; 4]) -> RgbaVideoLayer<'static> {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _ in 0..(SIZE * SIZE) {
        pixels.extend_from_slice(&rgba);
    }
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    RgbaVideoLayer::new(SIZE, SIZE, leaked).expect("a flat layer")
}

/// Composites `over` (masked) above a blue base and reports the pixel at
/// `(x, y)`. The base makes an unmasked pixel obviously different from a
/// masked one: the layer is red, the base is blue.
fn masked_pixel(mask: Mask, x: u32, y: u32) -> [u8; 4] {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            println!("MASK UNVERIFIED no usable wgpu adapter: {error}");
            return [0, 0, 0, 0];
        }
    };
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(flat([0, 0, 255, 255])),
                CompositorLayer::Rgba(flat([255, 0, 0, 255]).with_mask(Some(mask))),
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

/// The default mask changes nothing: a full-layer rectangle with no feather is
/// the same picture as no mask at all.
#[test]
fn a_default_mask_hides_nothing() {
    let identity = Mask::default();
    assert!(identity.is_identity());
    assert_eq!(masked_pixel(identity, 0, 0), [255, 0, 0, 255]);
}

/// A rectangle covering the left half keeps the left and reveals the base on the
/// right.
#[test]
fn a_rectangle_half_hides_the_other_half() {
    let mask = Mask {
        shape: MaskShape::Rectangle,
        centre_x_basis_points: 2_500,
        centre_y_basis_points: 5_000,
        width_basis_points: 5_000,
        height_basis_points: 10_000,
        ..Mask::default()
    };
    assert_eq!(
        masked_pixel(mask, 2, 16),
        [255, 0, 0, 255],
        "inside the left half"
    );
    assert_eq!(masked_pixel(mask, 29, 16), [0, 0, 255, 255], "outside it");
}

/// An ellipse narrows as it leaves its centre row, which is what makes it an
/// ellipse and not a rectangle.
#[test]
fn an_ellipse_is_round() {
    let mask = Mask {
        shape: MaskShape::Ellipse,
        width_basis_points: 10_000,
        height_basis_points: 10_000,
        ..Mask::default()
    };
    // The centre row reaches almost to the frame edge.
    assert_eq!(
        masked_pixel(mask, 1, 16),
        [255, 0, 0, 255],
        "on the wide axis"
    );
    // Near the top, the same column is outside the ellipse.
    assert_eq!(
        masked_pixel(mask, 1, 1),
        [0, 0, 255, 255],
        "off the round edge"
    );
    assert_eq!(
        masked_pixel(mask, 16, 1),
        [255, 0, 0, 255],
        "still near the centre"
    );
}

/// Inverting a mask swaps what it keeps, so the same geometry can cut a hole.
#[test]
fn an_inverted_mask_cuts_a_hole() {
    let mask = Mask {
        shape: MaskShape::Ellipse,
        width_basis_points: 5_000,
        height_basis_points: 5_000,
        inverted: true,
        ..Mask::default()
    };
    assert_eq!(masked_pixel(mask, 16, 16), [0, 0, 255, 255], "the hole");
    assert_eq!(
        masked_pixel(mask, 1, 1),
        [255, 0, 0, 255],
        "outside the hole"
    );
}

/// A feather fades the edge instead of cutting it, so the pixels along the
/// boundary are a mix rather than one colour or the other.
#[test]
fn a_feather_makes_the_edge_a_gradient() {
    let mask = Mask {
        shape: MaskShape::Rectangle,
        width_basis_points: 5_000,
        height_basis_points: 10_000,
        feather_basis_points: 2_500,
        ..Mask::default()
    };
    // The rectangle spans 25 %..75 % of the width, so x = 12 is well inside,
    // x = 9 sits on the feathered boundary and x = 2 is outside.
    let inside = masked_pixel(mask, 12, 16);
    let edge = masked_pixel(mask, 9, 16);
    let outside = masked_pixel(mask, 2, 16);
    assert_eq!(inside, [255, 0, 0, 255], "well inside the shape");
    assert_eq!(outside, [0, 0, 255, 255], "well outside it");
    assert!(
        edge[0] > 0 && edge[0] < 255 && edge[2] > 0,
        "the feathered edge must be a mix of both pictures, got {edge:?}"
    );
}

/// A rotated rectangle's edges are not axis aligned, which is the one property a
/// mask rotation has to have.
#[test]
fn a_rotated_rectangle_turns_its_edges() {
    // A wide, short band across the middle: it keeps a point left of centre and
    // drops a point above it. A quarter turn swaps both answers.
    let upright = Mask {
        shape: MaskShape::Rectangle,
        width_basis_points: 6_000,
        height_basis_points: 1_000,
        ..Mask::default()
    };
    let turned = Mask {
        rotation_milli_degrees: 90_000,
        ..upright
    };
    assert_eq!(
        masked_pixel(upright, 10, 16),
        [255, 0, 0, 255],
        "upright, left"
    );
    assert_eq!(
        masked_pixel(upright, 16, 10),
        [0, 0, 255, 255],
        "upright, above"
    );
    assert_eq!(
        masked_pixel(turned, 10, 16),
        [0, 0, 255, 255],
        "turned, left"
    );
    assert_eq!(
        masked_pixel(turned, 16, 10),
        [255, 0, 0, 255],
        "turned, above"
    );
}

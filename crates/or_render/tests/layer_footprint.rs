//! Where a transformed layer actually lands, and what shape it covers.
//!
//! These lanes exist because the geometry was wrong in a way no arithmetic test
//! could see: the fullscreen TRIANGLE that every layer pipeline draws has its
//! hypotenuse outside the viewport only at full size. Scale that triangle to
//! 50 % and the diagonal runs from (1.5, -0.5) to (-0.5, 1.5) — straight through
//! the layer — so every scaled or corner-placed clip was a triangle with one
//! sloped edge. Measured on a 40x40 canvas, a half-scale layer covered
//! `x[10..39] y[0..29] count=690`: 690 pixels of a 400-pixel rectangle, with a
//! staircase down its right side.
use or_core::{Crop, Opacity, Transform};
use or_render::{CompositorLayer, RenderSize, RgbaVideoLayer};
mod support;

const SIZE: u32 = 40;

fn flat(rgba: [u8; 4]) -> &'static [u8] {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _ in 0..(SIZE * SIZE) {
        pixels.extend_from_slice(&rgba);
    }
    Box::leak(pixels.into_boxed_slice())
}

/// The rectangle one opaque red layer covers, as `(min_x, max_x, min_y, max_y,
/// count)`. Row 0 is the TOP of the frame.
fn footprint(transform: Transform) -> (u32, u32, u32, u32, u32) {
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let renderer = match support::device() {
        Ok((renderer, _paint)) => renderer,
        Err(error) => {
            println!("FOOTPRINT UNVERIFIED no usable wgpu adapter: {error}");
            return (0, 0, 0, 0, 0);
        }
    };
    let layer = RgbaVideoLayer::new(SIZE, SIZE, flat([255, 0, 0, 255]))
        .expect("a flat layer")
        .with_visual_settings(transform, Crop::NONE, Opacity::OPAQUE)
        .expect("a valid transform");
    let frame = renderer
        .composite_layers(size, &[CompositorLayer::Rgba(layer)])
        .expect("a composited frame");
    let pixels = frame.pixels();
    let (mut min_x, mut max_x, mut min_y, mut max_y, mut count) = (SIZE, 0, SIZE, 0, 0);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let index = ((y * SIZE + x) * 4) as usize;
            if pixels[index] > 128 {
                count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    (min_x, max_x, min_y, max_y, count)
}

/// A half-scale layer covers the MIDDLE half, as a rectangle.
///
/// This is the lane the triangle failed: its count was 690 rather than 400 and
/// its `max_x` reached the right edge.
#[test]
fn a_scaled_layer_covers_a_rectangle_not_a_triangle_when_adapter_is_available() {
    let (min_x, max_x, min_y, max_y, count) = footprint(Transform {
        scale_x_milli: 500,
        scale_y_milli: 500,
        ..Transform::IDENTITY
    });
    if count == 0 {
        return;
    }
    assert_eq!(
        (min_x, max_x, min_y, max_y),
        (10, 29, 10, 29),
        "a half-scale layer must sit in the middle half, not run to an edge"
    );
    assert_eq!(
        count,
        20 * 20,
        "half of 40 by half of 40 is 400 pixels; a triangle leaves a wedge out"
    );
}

/// Each half-layout covers exactly its own half, edge to edge.
#[test]
fn each_half_layout_covers_its_own_half_when_adapter_is_available() {
    let cases = [
        ("left", -250, 0, 500, 1000, (0, 19, 0, 39)),
        ("right", 250, 0, 500, 1000, (20, 39, 0, 39)),
        ("top", 0, -250, 1000, 500, (0, 39, 0, 19)),
        ("bottom", 0, 250, 1000, 500, (0, 39, 20, 39)),
    ];
    for (label, x, y, scale_x, scale_y, expected) in cases {
        let (min_x, max_x, min_y, max_y, count) = footprint(Transform {
            x_milli_canvas: x,
            y_milli_canvas: y,
            scale_x_milli: scale_x,
            scale_y_milli: scale_y,
            ..Transform::IDENTITY
        });
        if count == 0 {
            return;
        }
        assert_eq!(
            (min_x, max_x, min_y, max_y),
            expected,
            "the {label} half must cover exactly its half of the frame"
        );
        assert_eq!(
            count,
            20 * 40,
            "half the frame is 800 pixels; the {label} half covered {count}"
        );
    }
}

/// A positive `y_milli_canvas` moves the layer DOWN the frame.
///
/// Worth a lane because it is the one sign in the transform a person cannot
/// read off the number: the shader negates it into its own clip space, so the
/// stored value is a screen measurement and not a clip-space one.
#[test]
fn a_positive_y_moves_a_layer_down_the_frame_when_adapter_is_available() {
    let (_, _, up_top, _, up_count) = footprint(Transform {
        y_milli_canvas: -250,
        scale_x_milli: 500,
        scale_y_milli: 500,
        ..Transform::IDENTITY
    });
    if up_count == 0 {
        return;
    }
    let (_, _, down_top, _, down_count) = footprint(Transform {
        y_milli_canvas: 250,
        scale_x_milli: 500,
        scale_y_milli: 500,
        ..Transform::IDENTITY
    });
    assert!(
        up_top < down_top,
        "a negative Y must sit nearer the top of the frame: -250 started at row \
         {up_top}, +250 at row {down_top}"
    );
    assert_eq!(down_count, up_count, "the two must cover the same amount");
}

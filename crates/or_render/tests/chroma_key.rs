//! What a chroma key removes, and what it leaves behind.
//!
//! The key is the third compositing primitive: a mask shapes a layer, a blend
//! mode combines it, and a key decides which pixels exist at all based on their
//! colour. These lanes composite real pixels on the device, because the matte
//! lives in a shader and a key that is plumbed but never applied looks identical
//! in the inspector to one that works.
use or_core::ChromaKey;
use or_render::{CompositorLayer, RenderDevice, RenderSize, RgbaVideoLayer};
use std::future::Future;
use std::task::{Context, Poll, Waker};

const SIZE: u32 = 16;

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

fn flat(rgba: [u8; 4]) -> RgbaVideoLayer<'static> {
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _ in 0..(SIZE * SIZE) {
        pixels.extend_from_slice(&rgba);
    }
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    RgbaVideoLayer::new(SIZE, SIZE, leaked).expect("a flat layer")
}

/// Composites `over` (keyed) above an opaque blue base and reports the centre
/// pixel. Blue underneath makes a keyed pixel obvious: it shows the base.
fn keyed_pixel(over: [u8; 4], key: Option<ChromaKey>) -> [u8; 4] {
    let renderer = match block_on(RenderDevice::new()) {
        Ok(renderer) => renderer,
        Err(error) => {
            println!("KEY UNVERIFIED no usable wgpu adapter: {error}");
            return [0, 0, 0, 0];
        }
    };
    let size = RenderSize::new(SIZE, SIZE).expect("a non-zero size");
    let frame = renderer
        .composite_layers(
            size,
            &[
                CompositorLayer::Rgba(flat([20, 20, 220, 255])),
                CompositorLayer::Rgba(flat(over).with_chroma_key(key)),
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

fn green() -> ChromaKey {
    ChromaKey {
        red: 0,
        green: 255,
        blue: 0,
        similarity_basis_points: 4_000,
        smoothness_basis_points: 1_000,
        spill_basis_points: 10_000,
    }
}

/// A pixel that is the key colour disappears and the layer under it shows.
#[test]
fn the_key_colour_goes_transparent() {
    assert_eq!(
        keyed_pixel([0, 255, 0, 255], Some(green())),
        [20, 20, 220, 255]
    );
}

/// A pixel far from the key colour keeps full opacity.
#[test]
fn a_distant_colour_survives() {
    assert_eq!(
        keyed_pixel([220, 30, 30, 255], Some(green())),
        [220, 30, 30, 255]
    );
}

/// The matte is taken in chroma, not in RGB: a dark and a bright green both key
/// out, which is the property an evenly lit screen depends on.
#[test]
fn brightness_does_not_protect_the_key_colour() {
    let dark_green = [0, 120, 0, 255];
    let bright_green = [0, 255, 0, 255];
    let dark = keyed_pixel(dark_green, Some(green()));
    let bright = keyed_pixel(bright_green, Some(green()));
    assert_eq!(dark, [20, 20, 220, 255], "a dim green must still key out");
    assert_eq!(bright, [20, 20, 220, 255], "a bright green must key out");
}

/// A larger similarity makes more colours transparent, so the same pixel can
/// survive a tight key and disappear under a wide one.
#[test]
fn similarity_decides_how_much_keys_out() {
    // Spill is off in both keys so this lane measures the matte alone: with
    // spill on, a pale green that survives the matte is still desaturated, which
    // would hide whether it was kept or removed.
    let pale = [120, 200, 120, 255];
    let tight = ChromaKey {
        similarity_basis_points: 500,
        spill_basis_points: 0,
        ..green()
    };
    let wide = ChromaKey {
        similarity_basis_points: 5_000,
        spill_basis_points: 0,
        ..green()
    };
    assert_eq!(
        keyed_pixel(pale, Some(tight)),
        [120, 200, 120, 255],
        "kept by a tight key"
    );
    assert_eq!(
        keyed_pixel(pale, Some(wide)),
        [20, 20, 220, 255],
        "removed by a wide one"
    );
}

/// A key that removes nothing still returns the picture, so the shortcut for an
/// unused key cannot change the frame.
#[test]
fn an_inert_key_changes_nothing() {
    let inert = ChromaKey {
        similarity_basis_points: 0,
        smoothness_basis_points: 0,
        spill_basis_points: 0,
        ..green()
    };
    assert!(inert.removes_nothing());
    assert_eq!(keyed_pixel([0, 255, 0, 255], Some(inert)), [0, 255, 0, 255]);
    assert_eq!(keyed_pixel([0, 255, 0, 255], None), [0, 255, 0, 255]);
}

/// Spill suppression pulls the keyed hue out of a pixel that kept some of it,
/// so a green rim left by the matte does not stay green.
#[test]
fn spill_suppression_desaturates_towards_the_key() {
    // A skin tone with a green cast: it is far enough from the key to stay
    // opaque, but its chroma leans towards the key.
    let rim = [150, 170, 120, 255];
    let suppressed = keyed_pixel(
        rim,
        Some(ChromaKey {
            spill_basis_points: 10_000,
            ..green()
        }),
    );
    assert_eq!(suppressed[3], 255, "the pixel must stay opaque");
    // Removing the cast makes the channels converge: the green no longer stands
    // above red and blue by as much.
    let before = i32::from(rim[1]) - i32::from(rim[0]);
    let after = i32::from(suppressed[1]) - i32::from(suppressed[0]);
    assert!(
        after < before,
        "spill suppression must reduce the green cast: before {before}, after {after}"
    );
}

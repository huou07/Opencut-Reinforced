//! A glow adds light back; a grain must be the same grain every time.

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: usize = 64;
const HEIGHT: usize = 64;

/// A dark frame with one bright square in the middle.
fn lit_square() -> Vec<u8> {
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[3] = 255;
    }
    for row in 28..36 {
        for column in 28..36 {
            let at = (row * WIDTH + column) * 4;
            pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    pixels
}

fn flat(value: u8) -> Vec<u8> {
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = value;
        pixel[1] = value;
        pixel[2] = value;
        pixel[3] = 255;
    }
    pixels
}

fn apply(pixels: &[u8], effects: &[EffectReference]) -> Vec<u8> {
    process_visual_rgba(WIDTH as u32, HEIGHT as u32, pixels, effects, &[]).expect("the effect runs")
}

fn luma_at(pixels: &[u8], x: usize, y: usize) -> u8 {
    pixels[(y * WIDTH + x) * 4]
}

fn mean_luma(pixels: &[u8]) -> f64 {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| f64::from(pixel[0]))
        .sum::<f64>()
        / (WIDTH * HEIGHT) as f64
}

/// A glow adds light around a bright source, never inside a dark one.
#[test]
fn a_glow_adds_light_around_the_bright_part_only() {
    let pixels = lit_square();
    let before_near = luma_at(&pixels, 24, 32);
    let before_far = luma_at(&pixels, 2, 2);
    let glowing = apply(
        &pixels,
        &[EffectReference::Glow {
            radius_milli: 8_000,
            amount_basis_points: 6_000,
        }],
    );
    assert!(
        luma_at(&glowing, 24, 32) > before_near + 8,
        "a glow must light the pixels beside the source: {before_near} -> {}",
        luma_at(&glowing, 24, 32)
    );
    assert_eq!(
        luma_at(&glowing, 2, 2),
        before_far,
        "a glow must not spread as far as the frame corner"
    );
}

/// A frame with nothing bright enough gains nothing at all.
#[test]
fn a_glow_leaves_a_dark_frame_alone() {
    // 0x40 is a quarter of full scale, well under the half-way threshold.
    let pixels = flat(0x40);
    let glowing = apply(
        &pixels,
        &[EffectReference::Glow {
            radius_milli: 12_000,
            amount_basis_points: 10_000,
        }],
    );
    assert_eq!(
        mean_luma(&glowing),
        mean_luma(&pixels),
        "a frame whose brightest pixel is below the threshold must not haze"
    );
}

/// A glow only ever adds: no pixel may come out darker than it went in.
#[test]
fn a_glow_never_darkens() {
    let pixels = lit_square();
    let glowing = apply(
        &pixels,
        &[EffectReference::Glow {
            radius_milli: 6_000,
            amount_basis_points: 10_000,
        }],
    );
    for (index, (before, after)) in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(glowing.as_chunks::<4>().0.iter())
        .enumerate()
    {
        assert!(
            after[0] >= before[0],
            "pixel {index} darkened: {} -> {}",
            before[0],
            after[0]
        );
    }
}

/// Zero is the identity for both effects.
#[test]
fn a_zero_amount_is_the_identity() {
    let pixels = lit_square();
    for effect in [
        EffectReference::Glow {
            radius_milli: 5_000,
            amount_basis_points: 0,
        },
        EffectReference::Glow {
            radius_milli: 0,
            amount_basis_points: 5_000,
        },
        EffectReference::Grain {
            amount_basis_points: 0,
            size_hundredths: 2,
        },
    ] {
        assert_eq!(
            apply(&pixels, &[effect]),
            pixels,
            "{effect:?} at zero moved"
        );
    }
}

/// The same frame gives byte-identical grain twice.
///
/// This is the whole reason the grain is a hash of the position rather than a
/// random draw: preview and export must agree, and a golden frame has to be
/// comparable.
#[test]
fn a_grain_is_the_same_grain_every_time() {
    let pixels = flat(0x80);
    let effect = EffectReference::Grain {
        amount_basis_points: 4_000,
        size_hundredths: 3,
    };
    let first = apply(&pixels, &[effect]);
    let second = apply(&pixels, &[effect]);
    assert_eq!(first, second, "the grain must not change between renders");
    // And it must actually be grain: a flat frame must stop being flat.
    assert_ne!(
        first, pixels,
        "a grain at 40 % on a flat frame changed nothing"
    );
}

/// Grain is monochrome: the three channels of a flat grey move together.
#[test]
fn a_grain_moves_the_channels_together() {
    let pixels = flat(0x80);
    let grained = apply(
        &pixels,
        &[EffectReference::Grain {
            amount_basis_points: 5_000,
            size_hundredths: 2,
        }],
    );
    for (index, pixel) in grained.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            (pixel[0], pixel[1], pixel[2]),
            (pixel[0], pixel[0], pixel[0]),
            "pixel {index} was tinted by the grain: {pixel:?}"
        );
    }
}

/// A coarser grain repeats over larger cells.
#[test]
fn a_coarse_grain_shares_its_value_across_a_cell() {
    let pixels = flat(0x80);
    let fine = apply(
        &pixels,
        &[EffectReference::Grain {
            amount_basis_points: 6_000,
            size_hundredths: 1,
        }],
    );
    let coarse = apply(
        &pixels,
        &[EffectReference::Grain {
            amount_basis_points: 6_000,
            size_hundredths: 8,
        }],
    );
    // Within one 8x8 cell a coarse grain is one value; a fine grain is not.
    let cell = |pixels: &[u8]| -> Vec<u8> {
        (0..8)
            .flat_map(|row| (0..8).map(move |column| luma_at(pixels, column, row)))
            .collect()
    };
    let coarse_cell = cell(&coarse);
    assert!(
        coarse_cell.iter().all(|value| *value == coarse_cell[0]),
        "a coarse grain must be one value per cell: {coarse_cell:?}"
    );
    let fine_cell = cell(&fine);
    assert!(
        fine_cell.iter().any(|value| *value != fine_cell[0]),
        "a fine grain must vary inside a cell"
    );
}

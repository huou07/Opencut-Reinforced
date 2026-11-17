//! The shaped kernels: spin and zoom.
//!
//! A kernel is only worth having if it is measurably a *different* blur from the
//! one already there. These lanes therefore compare the variants against the
//! isotropic gaussian on the same picture, rather than only asserting that each
//! one changes something.

use or_core::EffectReference;
use or_render::process_visual_rgba;

/// Odd on purpose: the kernels rotate about the frame centre, and an even side
/// puts that centre between two pixels, so a symmetric sweep would come out one
/// pixel asymmetric for a reason that has nothing to do with the kernel.
const WIDTH: usize = 65;
const HEIGHT: usize = 65;

/// A picture with one bright pixel far from a dark surround.
///
/// Everything these kernels claim is about **where** energy moves, so the fixture
/// has to put energy in a known place: a single point answers "did the smear go
/// along the radius or along the arc?" without averaging the answer away.
fn point_at(x: usize, y: usize) -> Vec<u8> {
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[3] = 255;
    }
    let at = (y * WIDTH + x) * 4;
    pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
    pixels
}

fn apply(pixels: &[u8], effects: &[EffectReference]) -> Vec<u8> {
    process_visual_rgba(WIDTH as u32, HEIGHT as u32, pixels, effects, &[]).expect("the effect runs")
}

fn luma(pixels: &[u8], x: usize, y: usize) -> u8 {
    let at = (y * WIDTH + x) * 4;
    pixels[at]
}

/// Where the energy ended up, as the centroid of the bright pixels.
fn centroid(pixels: &[u8]) -> (f32, f32) {
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    let mut total = 0.0;
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let weight = f32::from(luma(pixels, x, y));
            if weight > 8.0 {
                sum_x += weight * x as f32;
                sum_y += weight * y as f32;
                total += weight;
            }
        }
    }
    (sum_x / total, sum_y / total)
}

/// A spin moves a point along its own arc: its radius stays, its angle changes.
#[test]
fn a_spin_smears_along_an_arc_and_keeps_the_radius() {
    // A point on the horizontal axis to the right of centre, at radius 20.
    let centre = (WIDTH as f32 - 1.0) * 0.5;
    let pixels = point_at((centre + 20.0) as usize, centre as usize);
    let spun = apply(
        &pixels,
        &[EffectReference::SpinBlur {
            sweep_milli_degrees: 60_000,
        }],
    );
    let (x, y) = centroid(&spun);
    let radius_before = 20.0_f32;
    let radius_after = ((x - centre).powi(2) + (y - centre).powi(2)).sqrt();
    assert!(
        (radius_after - radius_before).abs() < 2.0,
        "a spin must keep the radius: {radius_before} -> {radius_after}"
    );
    // And it must have left the horizontal axis: the smear is an arc, not a line.
    let spread = (0..HEIGHT)
        .flat_map(|row| (0..WIDTH).map(move |column| (column, row)))
        .filter(|(column, row)| luma(&spun, *column, *row) > 8)
        .map(|(_, row)| row)
        .max()
        .unwrap_or(0)
        - (0..HEIGHT)
            .flat_map(|row| (0..WIDTH).map(move |column| (column, row)))
            .filter(|(column, row)| luma(&spun, *column, *row) > 8)
            .map(|(_, row)| row)
            .min()
            .unwrap_or(0);
    assert!(
        spread >= 4,
        "a spin on a horizontal point must smear vertically too: spread {spread}"
    );
}

/// A zoom keeps the angle and changes the radius: the smear is radial.
#[test]
fn a_zoom_smears_toward_the_centre_and_keeps_the_angle() {
    let centre = (WIDTH as f32 - 1.0) * 0.5;
    let pixels = point_at((centre + 20.0) as usize, centre as usize);
    let zoomed = apply(
        &pixels,
        &[EffectReference::ZoomBlur {
            amount_basis_points: 4_000,
        }],
    );
    // Brightness must now sit closer to the centre along the same axis, and must
    // not have moved off it.
    let (_x, y) = centroid(&zoomed);
    assert!(
        (y - centre).abs() < 2.0,
        "a zoom must stay on the radius: y moved to {y}"
    );
    let inward = (0..WIDTH)
        .filter(|column| luma(&zoomed, *column, centre as usize) > 8)
        .min()
        .unwrap_or(WIDTH);
    assert!(
        (inward as f32) < centre + 20.0,
        "a zoom must reach inward from the point: leftmost bright is {inward}"
    );
}

/// Neither variant may be the isotropic gaussian wearing a different name.
#[test]
fn the_shaped_kernels_differ_from_the_isotropic_blur() {
    let centre = (WIDTH as f32 - 1.0) * 0.5;
    let pixels = point_at((centre + 20.0) as usize, centre as usize);
    let blurred = apply(
        &pixels,
        &[EffectReference::GaussianBlur {
            radius_milli: 6_000,
        }],
    );
    let spun = apply(
        &pixels,
        &[EffectReference::SpinBlur {
            sweep_milli_degrees: 60_000,
        }],
    );
    let zoomed = apply(
        &pixels,
        &[EffectReference::ZoomBlur {
            amount_basis_points: 4_000,
        }],
    );
    assert_ne!(blurred, spun, "a spin must not be the gaussian");
    assert_ne!(blurred, zoomed, "a zoom must not be the gaussian");
    assert_ne!(spun, zoomed, "a spin must not be a zoom");
}

/// Zero is the identity, in both directions of the sign.
#[test]
fn a_zero_amount_is_the_identity() {
    let pixels = point_at(41, 32);
    for effect in [
        EffectReference::SpinBlur {
            sweep_milli_degrees: 0,
        },
        EffectReference::ZoomBlur {
            amount_basis_points: 0,
        },
    ] {
        let processed = apply(&pixels, &[effect]);
        assert_eq!(processed, pixels, "{effect:?} at zero changed the picture");
    }
}

/// A symmetric sweep leaves a symmetric frame symmetric.
///
/// The sharpest guard against an off-by-one in the rotation sign: a point on the
/// vertical axis swept equally both ways must produce a left-right mirror image.
#[test]
fn a_symmetric_sweep_stays_symmetric() {
    let centre = (WIDTH as f32 - 1.0) * 0.5;
    let pixels = point_at(centre as usize, (centre + 20.0) as usize);
    let spun = apply(
        &pixels,
        &[EffectReference::SpinBlur {
            sweep_milli_degrees: 40_000,
        }],
    );
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            let mirror = WIDTH - 1 - column;
            let left = luma(&spun, column, row);
            let right = luma(&spun, mirror, row);
            assert!(
                left.abs_diff(right) <= 2,
                "row {row} column {column}: {left} vs {right}"
            );
        }
    }
}

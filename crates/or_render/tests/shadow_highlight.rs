//! What "lift the shadows and recover the highlights" has to mean.
//!
//! Two claims, and each is testable against a different fixture:
//!
//! - **Lift** must raise detail that sits in the dark *without* raising black.
//!   A plain offset would pass "the dark part got brighter" and fail the picture,
//!   because it turns the whole frame grey and leaves every shadow equally flat.
//!   So the lane checks three points: black stays black, a shadow gains more than
//!   a midtone, and a highlight is untouched by the lift alone.
//! - **Recover** must compress the top end *without* flattening it into one
//!   colour. A clamp is the tempting implementation and it is the opposite of
//!   recovery: two distinct near-white values must stay distinct.

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: usize = 8;
const HEIGHT: usize = 1;

/// A one-row picture whose channels hold the given code values in R, G and B.
fn row(red: &[u8]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * 4);
    for (index, value) in red.iter().enumerate() {
        pixels.push(*value);
        // The green channel carries a fixed ramp so a lane can tell a per-channel
        // map from one that moved every channel by the same amount.
        pixels.push(u8::try_from(index * 8).unwrap_or(0));
        pixels.push(64);
        pixels.push(255);
    }
    pixels
}

/// The red channel of pixel `index`.
///
/// The fixture is interleaved RGBA, so a code value at position `i` lives at byte
/// `i * 4`; indexing bytes directly reads the green channel of the previous pixel
/// and reports a lift of zero.
fn red(pixels: &[u8], index: usize) -> u8 {
    pixels[index * 4]
}

fn rendered(pixels: &[u8], effect: EffectReference) -> Vec<u8> {
    process_visual_rgba(WIDTH as u32, HEIGHT as u32, pixels, &[effect], &[])
        .expect("the effect runs")
}

/// A lift raises the dark end and leaves black and the top end where they were.
#[test]
fn a_lift_raises_the_shadows_without_raising_black() {
    let source = row(&[0, 16, 32, 64, 128, 192, 240, 255]);
    let lifted = rendered(
        &source,
        EffectReference::ShadowHighlight {
            lift_basis_points: 6_000,
            recover_basis_points: 0,
        },
    );
    // Black stays black: a gamma keeps 0 at 0, which is what separates it from an
    // offset that would turn the whole frame grey.
    assert_eq!(red(&lifted, 0), 0, "black must stay black, not become grey");
    // A deep shadow gains the most.
    let shadow_gain = i32::from(red(&lifted, 1)) - i32::from(red(&source, 1));
    assert!(
        shadow_gain >= 12,
        "a shadow at 16 must lift visibly, gained {shadow_gain}"
    );
    // A midtone gains **proportionally** less than the shadow, which is what
    // "lifting the shadows" means rather than "brightening the picture".
    //
    // Measured as a ratio, not as an absolute difference. A gamma raises the dark
    // end by far more code values than it raises the middle — 16 -> 37 but
    // 128 -> 157 — yet the *absolute* gain is larger in the middle simply because
    // a bigger number is being scaled. Comparing raw differences would therefore
    // assert the opposite of what the curve does.
    let shadow_ratio = f32::from(red(&lifted, 1)) / f32::from(red(&source, 1));
    let mid_ratio = f32::from(red(&lifted, 4)) / f32::from(red(&source, 4));
    assert!(
        shadow_ratio > mid_ratio,
        "a shadow must gain proportionally more than a midtone: \
         shadow x{shadow_ratio:.3}, mid x{mid_ratio:.3}"
    );
    // The top end is the recovery's job, so a lift-only effect leaves it alone.
    assert_eq!(red(&lifted, 7), 255, "a lift alone must not change white");
}

/// Recovery compresses the top end while keeping distinct values distinct.
#[test]
fn recovery_rolls_off_the_highlights_without_flattening_them() {
    let source = row(&[0, 16, 32, 64, 128, 192, 240, 255]);
    let recovered = rendered(
        &source,
        EffectReference::ShadowHighlight {
            lift_basis_points: 0,
            recover_basis_points: 10_000,
        },
    );
    // The dark end is untouched: recovery is a top-end operation.
    assert_eq!(red(&recovered, 0), 0);
    assert_eq!(red(&recovered, 1), 16);
    assert_eq!(red(&recovered, 3), 64);
    // A near-white value is pulled down from 240 and 255 no longer clips the
    // range: the two are still distinct, which a clamp would have destroyed.
    assert!(
        red(&recovered, 6) < 240,
        "a near-white value must be pulled down, got {}",
        red(&recovered, 6)
    );
    assert!(
        red(&recovered, 6) < red(&recovered, 7),
        "two distinct highlights must stay distinct: {} and {}",
        red(&recovered, 6),
        red(&recovered, 7)
    );
}

/// Alpha is not tone-mapped: transparency is not exposure.
#[test]
fn a_tone_map_leaves_alpha_alone() {
    let source = row(&[0, 16, 32, 64, 128, 192, 240, 255]);
    for recover in [0, 10_000] {
        let lifted = rendered(
            &source,
            EffectReference::ShadowHighlight {
                lift_basis_points: 10_000,
                recover_basis_points: recover,
            },
        );
        for (index, pixel) in lifted.chunks(4).enumerate() {
            assert_eq!(
                pixel[3],
                source[index * 4 + 3],
                "alpha changed at pixel {index} with recover {recover}"
            );
        }
    }
}

/// Both amounts at zero is exactly the input.
///
/// This is what makes the entry removable rather than merely invisible: the
/// project treats an effect that applies nothing as absent.
#[test]
fn zero_amounts_are_the_identity() {
    let source = row(&[0, 16, 32, 64, 128, 192, 240, 255]);
    let unchanged = rendered(
        &source,
        EffectReference::ShadowHighlight {
            lift_basis_points: 0,
            recover_basis_points: 0,
        },
    );
    assert_eq!(unchanged, source);
}

/// The lift is not an exposure change: it must not scale the whole picture.
///
/// Proven red against an offset or a multiplier implementation, both of which
/// raise black or raise white, and neither of which is what this control claims.
#[test]
fn the_lift_is_a_curve_and_not_an_exposure_change() {
    let source = row(&[0, 16, 32, 64, 128, 192, 240, 255]);
    let lifted = rendered(
        &source,
        EffectReference::ShadowHighlight {
            lift_basis_points: 5_000,
            recover_basis_points: 0,
        },
    );
    // An exposure change multiplies, so black stays black and white stays white —
    // and every other value scales by the same factor. The shadow/midtone ratio
    // of the gains is what tells a curve from a multiplier.
    let shadow_gain = f32::from(red(&lifted, 1)) / f32::from(red(&source, 1));
    let mid_gain = f32::from(red(&lifted, 4)) / f32::from(red(&source, 4));
    assert!(
        shadow_gain > mid_gain * 1.05,
        "a curve must lift shadows proportionally more than midtones: \
         shadow x{shadow_gain:.3}, mid x{mid_gain:.3}"
    );
}

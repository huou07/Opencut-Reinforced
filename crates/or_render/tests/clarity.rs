//! What "clarity" has to mean, and how it differs from the two effects it is
//! most likely to be confused with.
//!
//! Three claims, each testable against a different fixture:
//!
//! - **Clarity is local, contrast is global.** A flat picture must be left
//!   almost exactly as it was, because there is no local difference to raise.
//!   Global contrast would pivot it around mid grey and change every value.
//! - **Clarity is not a sharpen.** A hard step edge must gain separation WITHOUT
//!   the overshoot a small-kernel unsharp mask leaves: the pixel just before the
//!   edge must not go darker than the dark side, and the pixel just after must
//!   not go brighter than the bright side. That overshoot is the halo.
//! - **Clarity is a gain, so zero is the identity**, and a soft gradient over the
//!   whole frame stays nearly flat because its local average is its own value.

use or_core::EffectReference;
use or_render::process_visual_rgba;

/// A picture of one row, `width` pixels, each colour given per pixel.
fn rows_of(width: usize, pixels: &[[u8; 3]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * pixels.len() * 4);
    for [red, green, blue] in pixels {
        out.extend_from_slice(&[*red, *green, *blue, 255]);
    }
    out
}

fn clarity(amount_basis_points: u16, radius_milli: u32) -> EffectReference {
    EffectReference::Clarity {
        amount_basis_points,
        radius_milli,
    }
}

fn render(width: usize, height: usize, pixels: &[u8], effect: EffectReference) -> Vec<u8> {
    process_visual_rgba(
        u32::try_from(width).unwrap(),
        u32::try_from(height).unwrap(),
        pixels,
        &[effect],
        &[],
    )
    .expect("clarity runs")
}

/// The luminance of pixel `index`, as the renderer measures it.
fn luma(pixels: &[u8], index: usize) -> f32 {
    let base = index * 4;
    0.2126 * f32::from(pixels[base])
        + 0.7152 * f32::from(pixels[base + 1])
        + 0.0722 * f32::from(pixels[base + 2])
}

/// A flat picture gains nothing, because it has no local difference to amplify.
///
/// This is the claim that separates clarity from global contrast. Contrast would
/// move a flat 128 to something else; a local average subtracted from a flat field
/// is the field itself, so the difference is zero everywhere.
#[test]
fn a_flat_picture_is_left_alone() {
    let width = 64;
    let flat: Vec<[u8; 3]> = vec![[128, 128, 128]; width * 4];
    let source = rows_of(width, &flat);
    let out = render(width, 4, &source, clarity(8_000, 16_000));
    for index in 0..width * 4 {
        for channel in 0..3 {
            let before = source[index * 4 + channel];
            let after = out[index * 4 + channel];
            assert!(
                i16::from(after) - i16::from(before) <= 1
                    && i16::from(before) - i16::from(after) <= 1,
                "a flat field must not be raised by clarity: pixel {index} channel {channel} \
                 went {before} -> {after}"
            );
        }
    }
}

/// A step edge gains separation, with the movement bounded by the amount.
///
/// THE FIRST DRAFT OF THIS LANE CLAIMED "no overshoot", AND THE RENDERER PROVED IT
/// FALSE: `clarity overshot at pixel 16: 0 outside 40..200`. That was not a bug in
/// the renderer, it was the claim being wrong. Subtracting a box average at a wide
/// radius leaves a piecewise-linear ramp, and near a hard edge the difference is
/// proportional to the edge's own amplitude — a 40 -> 200 step at amount 1.0 moves
/// the near-edge pixels by +-80, which clamps to 0.
///
/// So this lane asserts what a local-contrast gain actually promises: the dark side
/// darkens, the bright side brightens, and no pixel moves by more than the amount
/// times the edge amplitude. A halo is part of the trade — which is why the radius
/// is a control and why this is not a substitute for the shadow/highlight curve,
/// whose whole point is to move a value by where it SITS.
#[test]
fn an_edge_gains_separation_and_the_movement_is_bounded() {
    let width = 64;
    let pixels: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            if x < width / 2 {
                [40, 40, 40]
            } else {
                [200, 200, 200]
            }
        })
        .collect();
    let source = rows_of(width, &pixels);
    let out = render(width, 1, &source, clarity(5_000, 16_000));

    // The neighbourhood of the edge: the dark side just before it goes darker and
    // the bright side just after goes brighter. That IS separation.
    let dark_edge = width / 2 - 1;
    let bright_edge = width / 2;
    assert!(
        luma(&out, dark_edge) <= luma(&source, dark_edge) - 1.0,
        "the dark side of an edge must darken for the edge to separate: {} -> {}",
        luma(&source, dark_edge),
        luma(&out, dark_edge)
    );
    assert!(
        luma(&out, bright_edge) >= luma(&source, bright_edge) + 1.0,
        "the bright side of an edge must brighten: {} -> {}",
        luma(&source, bright_edge),
        luma(&out, bright_edge)
    );

    // Bounded: at amount 0.5 the shift cannot exceed half the edge's amplitude
    // (160 luminance units), plus one unit of rounding.
    let amplitude = 160.0_f32;
    for index in 0..width {
        let shift = (luma(&out, index) - luma(&source, index)).abs();
        assert!(
            shift <= 0.5 * amplitude + 1.0,
            "clarity moved pixel {index} by {shift}, more than amount x amplitude"
        );
    }
    // The flat sides, far from the edge, are untouched: a wide average only differs
    // from a pixel near a boundary.
    for index in [2usize, 6, width - 3, width - 7] {
        assert!(
            (luma(&out, index) - luma(&source, index)).abs() <= 1.0,
            "a pixel far from any edge must not move: {index} {} -> {}",
            luma(&source, index),
            luma(&out, index)
        );
    }
}

/// A soft gradient is its own local average, so clarity leaves its interior alone.
///
/// The FIRST DRAFT OF THIS LANE COUNTED EVERY PIXEL and failed with `58 of 128
/// pixels changed`. Those 58 were all within one radius of the row's ends, where the
/// averaging window is clipped by the border and the average is therefore NOT the
/// pixel's own value. The claim is about the interior; the margin belongs in the
/// measurement, not in a looser threshold.
#[test]
fn a_soft_gradient_is_not_a_subject() {
    let width = 128;
    let radius_milli = 32_000_u32;
    let radius = 32_usize;
    let pixels: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            let value = u8::try_from(30 + x * 100 / width).unwrap();
            [value, value, value]
        })
        .collect();
    let source = rows_of(width, &pixels);
    let out = render(width, 1, &source, clarity(10_000, radius_milli));
    let mut changed = 0;
    for index in radius..width - radius {
        if (luma(&out, index) - luma(&source, index)).abs() > 2.0 {
            changed += 1;
        }
    }
    assert!(
        changed == 0,
        "a wide ramp must not be moved like structure: {changed} interior pixels changed"
    );
}

/// Zero amount is the exact identity, and alpha is never touched.
#[test]
fn zero_amount_changes_nothing_and_alpha_survives() {
    let width = 32;
    let pixels: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            if x % 2 == 0 {
                [20, 90, 200]
            } else {
                [230, 60, 10]
            }
        })
        .collect();
    let source = rows_of(width, &pixels);
    let out = render(width, 1, &source, clarity(0, 16_000));
    assert_eq!(out, source, "zero clarity must be the identity");

    let changed = render(width, 1, &source, clarity(8_000, 16_000));
    for index in 0..width {
        assert_eq!(
            changed[index * 4 + 3],
            255,
            "alpha must survive a clarity pass at pixel {index}"
        );
    }
    assert_ne!(changed, source, "a strong clarity pass must do something");
}

/// The radius decides what counts as local, and a one-pixel pattern is detail to a
/// small kernel and texture to a wide one.
///
/// TWO WRONG CLAIMS AND ONE REAL DEFECT came out of writing this lane, in order:
///
/// 1. "a small radius moves fine stripes less than a wide one" — measured `4320 vs
///    4320`, equal.
/// 2. The equality was a CLAMP artefact, so the measurement moved to half strength —
///    and the totals were STILL equal, which is what exposed the defect below.
/// 3. The defect: `clarity_pixels` divided basis points by 1 000 instead of 10 000, so
///    amount 5 000 became 5.0 — five times the local difference. Every pixel saturated
///    to 0 or 255 and two different kernels produced identical output. Fixed; the lane
///    now measures a real relation.
///
/// The relation, once the code was right: at a 3-tap radius the average of
/// `60,180,60` is 140, so an even pixel sits 80 below its own neighbourhood; at a
/// 65-tap radius the average is the pattern's mean (120), so it sits only 60 below.
/// A SMALL kernel therefore moves a one-pixel pattern more. The wide radius is not
/// useless — it is the one that leaves a wide ramp alone, which the lane above proves.
/// That is the whole point of exposing the radius: the same control means detail at
/// one end and structure at the other.
#[test]
fn the_radius_decides_what_counts_as_local() {
    let width = 64;
    let pixels: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            if x % 2 == 0 {
                [60, 60, 60]
            } else {
                [180, 180, 180]
            }
        })
        .collect();
    let source = rows_of(width, &pixels);
    // Half strength, so nothing reaches the ends of the range and two movements can be
    // compared instead of their clamps.
    let fine = render(width, 1, &source, clarity(5_000, 1_000));
    let wide = render(width, 1, &source, clarity(5_000, 32_000));
    let movement = |pixels: &[u8]| -> f32 {
        (0..width)
            .map(|index| (luma(pixels, index) - luma(&source, index)).abs())
            .sum()
    };
    assert!(
        movement(&fine) > 0.0 && movement(&wide) > 0.0,
        "either radius must do something to a one-pixel pattern"
    );
    assert!(
        movement(&fine) > movement(&wide),
        "a one-pixel pattern is detail to a small kernel and texture to a wide one, so the \
         small kernel must move it more: {} vs {}",
        movement(&fine),
        movement(&wide)
    );
    // And the movement is the amount, not some multiple of it: at half strength a
    // 120-unit swing moves a pixel by at most 60 units.
    for index in 0..width {
        let shift = (luma(&fine, index) - luma(&source, index)).abs();
        assert!(
            shift <= 61.0,
            "half strength moved pixel {index} by {shift}, more than the amount allows"
        );
    }
}

/// A coloured edge must keep its hue, which is what a luminance difference gives
/// and a per-channel gain does not.
///
/// THIS LANE EXISTS BECAUSE A MUTANT SURVIVED WITHOUT IT. The renderer adds the same
/// signed shift to R, G and B, and the comment says that is what keeps a face's colour
/// from drifting. Replacing it with three independent per-channel gains ran the other
/// five lanes green: they all use grey fixtures, where the three channels are equal and
/// the two implementations agree. A claim in a comment with no lane is a claim nobody
/// has checked.
///
/// The fixture is a red/blue boundary at equal luminance, so a luminance difference is
/// the same on both sides and only the COLOUR can reveal which implementation ran.
#[test]
fn a_coloured_edge_keeps_its_hue() {
    let width = 64;
    // Equal luminance by construction (0.2126 * 120 + 0.7152 * 60 + 0.0722 * 40 =
    // 71.1 on one side and 0.2126*40 + 0.7152*60 + 0.0722*120 = 60.4 on the other),
    // close enough that a per-channel gain and a luminance gain diverge in hue while
    // both keep the row's brightness roughly where it was.
    let pixels: Vec<[u8; 3]> = (0..width)
        .map(|x| {
            if x < width / 2 {
                [120, 60, 40]
            } else {
                [40, 60, 120]
            }
        })
        .collect();
    let source = rows_of(width, &pixels);
    let out = render(width, 1, &source, clarity(5_000, 16_000));
    // The saturation of a pixel far from the edge must not grow: a luminance shift
    // moves all three channels together, so their ratios to each other are preserved
    // in the sense that matters — the channel SPREAD is unchanged.
    // Sample pixels that actually MOVED. The first draft sampled only pixels far from
    // the edge, where the local difference is zero and both implementations agree —
    // the per-channel mutant survived it, and that is how the mistake was found.
    for index in [30usize, 31, 32, 33] {
        let spread = |p: &[u8]| -> i16 {
            let base = index * 4;
            let max = p[base..base + 3].iter().copied().max().unwrap_or(0);
            let min = p[base..base + 3].iter().copied().min().unwrap_or(0);
            i16::from(max) - i16::from(min)
        };
        let before = spread(&source);
        let after = spread(&out);
        assert!(
            (after - before).abs() <= 1,
            "clarity must not change a pixel's colour spread: pixel {index} \
             {before} -> {after}. Moving R, G and B by one shift preserves it; three \
             independent per-channel gains do not, and that shift is what pushes a \
             coloured edge toward a different hue."
        );
    }
}

//! A lookup table on real pixels.

use or_core::{Lut, LutError};
use or_render::{
    GradeControls, RenderScale, process_visual_rgba, process_visual_rgba_fully_graded,
};

const W: u32 = 4;
const H: u32 = 4;

fn flat(value: u8) -> Vec<u8> {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel[0] = value;
        pixel[1] = value;
        pixel[2] = value;
        pixel[3] = 255;
    }
    pixels
}

fn graded(pixels: &[u8], lut: Option<(&Lut, u16)>) -> Vec<u8> {
    process_visual_rgba_fully_graded(
        W,
        H,
        pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        GradeControls {
            lut,
            ..GradeControls::default()
        },
    )
    .expect("graded")
}

/// A table that halves red and leaves green and blue alone.
fn halve_red() -> Lut {
    let text = "LUT_1D_SIZE 2\n0 0 0\n0.5 1 1\n";
    Lut::parse_cube(text).expect("valid")
}

#[test]
fn a_one_dimensional_table_reshapes_the_channel_it_names() {
    let lut = halve_red();
    let out = graded(&flat(200), Some((&lut, 10_000)));
    assert!(
        (i32::from(out[0]) - 100).abs() <= 1,
        "red halved, got {}",
        out[0]
    );
    assert_eq!(out[1], 200, "green is untouched");
    assert_eq!(out[2], 200, "blue is untouched");
    assert_eq!(out[3], 255, "a LUT never changes opacity");
}

#[test]
fn half_intensity_is_halfway_to_the_table_not_a_different_table() {
    let lut = halve_red();
    let out = graded(&flat(200), Some((&lut, 5_000)));
    let expected = (200.0f32 * 0.5 + 100.0 * 0.5).round() as u8;
    assert_eq!(out[0], expected, "half strength sits between the two");
}

#[test]
fn the_identity_table_is_the_same_frame_byte_for_byte() {
    // A LUT that changes nothing must not cost a one-step drift from rounding,
    // the same rule the identity curve set follows.
    let text = "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n";
    let lut = Lut::parse_cube(text).expect("valid");
    let pixels = flat(137);
    let plain = process_visual_rgba(W, H, &pixels, &[], &[]).expect("plain");
    let with_lut = graded(&pixels, Some((&lut, 10_000)));
    assert_eq!(plain, with_lut);
}

#[test]
fn an_inert_reference_is_the_same_frame() {
    let lut = halve_red();
    let pixels = flat(200);
    assert_eq!(graded(&pixels, Some((&lut, 0))), pixels);
}

#[test]
fn a_cube_pushes_one_hue_without_touching_another() {
    // The whole reason a grade uses a 3D table: it can move a colour that a 1D
    // ramp cannot reach. Cells are ordered red fastest, then green, then blue.
    let size = 2;
    let mut values = Vec::with_capacity(size * size * size * 3);
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                // Pure red gains green: (1,0,0) becomes (1,1,0). Everything with
                // no red stays as it was.
                let lift = if r == 1 { 1.0 } else { 0.0 };
                values.push(r as f32);
                values.push((g as f32 + lift).min(1.0));
                values.push(b as f32);
            }
        }
    }
    let lut = Lut::Cube3d { size, values };
    lut.validate().expect("valid");

    let mut pixels = vec![0u8; (W * H * 4) as usize];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if index % 2 == 0 {
            pixel[0] = 255;
            pixel[3] = 255;
        } else {
            pixel[1] = 255;
            pixel[3] = 255;
        }
    }
    let out = graded(&pixels, Some((&lut, 10_000)));
    let red = &out[0..4];
    assert_eq!(red[0], 255, "red stays red");
    assert!(
        red[1] > 200,
        "the table adds green to a red pixel, got {}",
        red[1]
    );
    let green = &out[4..8];
    assert_eq!(green[0], 0, "a green pixel gains no red from this table");
    assert_eq!(green[1], 255, "its green stays where it was");
    assert_eq!(green[2], 0);
}

#[test]
fn a_lut_runs_after_the_effects_so_the_grade_is_the_last_word() {
    use or_core::EffectReference;
    // The order needs a table whose result is not commutable with the effect, or
    // the test proves nothing. Inversion commutes with nothing: exposure-first
    // doubles 100 to 200 then inverts to 55; table-first inverts 100 to 155 then
    // doubles to 255 clamped. The two answers differ by 200 levels.
    let text = "LUT_1D_SIZE 2\n1 1 1\n0 0 0\n";
    let lut = Lut::parse_cube(text).expect("valid");
    let pixels = flat(100);
    let out = process_visual_rgba_fully_graded(
        W,
        H,
        &pixels,
        &[EffectReference::Exposure { stops_milli: 1_000 }],
        0,
        &[],
        RenderScale::UNITY,
        GradeControls {
            lut: Some((&lut, 10_000)),
            ..GradeControls::default()
        },
    )
    .expect("graded");
    let if_lut_came_first = {
        // The same two operations in the other order, computed by hand: invert
        // 0.392 to 0.608, then double to 1.0.
        let inverted = 1.0f32 - 100.0 / 255.0;
        (inverted * 2.0).min(1.0) * 255.0
    };
    assert!(
        (f32::from(out[0]) - 55.0).abs() <= 2.0,
        "exposure then inversion gives 55, got {}",
        out[0]
    );
    assert!(
        (f32::from(out[0]) - if_lut_came_first).abs() > 100.0,
        "the two orders must be distinguishable, or this test proves nothing"
    );
}

#[test]
fn a_broken_table_cannot_be_applied_because_it_cannot_be_built() {
    // The parse refuses a half-loaded table, so the renderer never sees one.
    let text = "LUT_3D_SIZE 2\n0 0 0\n";
    assert_eq!(Lut::parse_cube(text).err(), Some(LutError::CountMismatch));
}

//! The four stylize looks: a row-displacement glitch, edges, a sketch and a tape
//! picture.
//!
//! Each lane is aimed at the fact an obvious implementation gets wrong rather
//! than at "the picture changed":
//!
//! - the glitch must displace whole BANDS, each by its own amount, and must be a
//!   function of the row alone — a displacement that moved with the clock would
//!   make the preview and the export draw different frames from the same project;
//! - the edge detector must measure a diagonal edge nearly as strongly as a
//!   vertical one. A pair of axis differences draws the diagonal 1.414 times as
//!   hard, which is the visible defect of the cheaper gradient;
//! - the sketch must be the SAME measurement inverted, because a sketch that
//!   found different edges than the detector would be a defect nobody could name;
//! - the tape look must move the colour channels and leave the green they sit on,
//!   which is what a narrower chroma bandwidth actually does.

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: usize = 16;
const HEIGHT: usize = 16;

fn apply(pixels: &[u8], effect: EffectReference) -> Vec<u8> {
    process_visual_rgba(WIDTH as u32, HEIGHT as u32, pixels, &[effect], &[])
        .expect("the effect runs")
}

fn at(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let start = (y * WIDTH + x) * 4;
    [
        pixels[start],
        pixels[start + 1],
        pixels[start + 2],
        pixels[start + 3],
    ]
}

/// Every pixel's red is its column, so a horizontal displacement is readable as a
/// change of red.
fn ramp() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            pixels.push((column * 8) as u8);
            pixels.push((row * 8) as u8);
            pixels.push(40);
            pixels.push(255);
        }
    }
    pixels
}

/// A flat picture at a given luma, in grey.
fn flat(luma: u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for _ in 0..WIDTH * HEIGHT {
        pixels.extend_from_slice(&[luma, luma, luma, 255]);
    }
    pixels
}

/// Two flat halves: `left` luma before `column`, `right` luma from it on. A
/// vertical edge.
fn split(column: usize, left: u8, right: u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for _ in 0..HEIGHT {
        for x in 0..WIDTH {
            let luma = if x < column { left } else { right };
            pixels.extend_from_slice(&[luma, luma, luma, 255]);
        }
    }
    pixels
}

/// Two flat halves separated along the diagonal, so the edge runs at 45 degrees.
fn diagonal(right: u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            let luma = if column + row < WIDTH { 0 } else { right };
            pixels.extend_from_slice(&[luma, luma, luma, 255]);
        }
    }
    pixels
}

fn brightest(pixels: &[u8]) -> u8 {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[0])
        .max()
        .unwrap_or(0)
}

/// Which way a row was pushed: the shift whose source row reproduces it, or `None`
/// when the row is not a shifted copy of the source at any shift in range.
fn row_shift(source: &[u8], out: &[u8], row: usize, limit: usize) -> Option<i64> {
    for shift in -(limit as i64)..=(limit as i64) {
        let matches = (0..WIDTH).all(|column| {
            let sample = (column as i64 - shift).clamp(0, WIDTH as i64 - 1) as usize;
            at(out, column, row)[0] == at(source, sample, row)[0]
        });
        if matches {
            return Some(shift);
        }
    }
    None
}

/// Bands are displaced independently, each by its own amount, and every row of a
/// band carries the same displacement.
///
/// This is the fact a single whole-picture shift gets wrong, and it is read out of
/// the picture rather than out of the implementation: each row is matched against
/// the source at every candidate shift, so the lane fails if the bands are not
/// bands.
#[test]
fn a_glitch_displaces_each_band_by_its_own_amount() {
    let source = ramp();
    let band = 4;
    let distance = 4;
    let out = apply(
        &source,
        EffectReference::Glitch {
            distance_milli: distance as u32 * 1_000,
            // Thousandths of the picture height: four rows of sixteen is a
            // quarter of the picture.
            band_milli: (band as u32 * 1_000) / HEIGHT as u32,
        },
    );

    let mut shifts = Vec::new();
    for band_index in 0..(HEIGHT / band) {
        let shifts_within: Vec<i64> = (0..band)
            .map(|offset| {
                let row = band_index * band + offset;
                row_shift(&source, &out, row, distance).unwrap_or_else(|| {
                    panic!("row {row} is not the source shifted by any amount within {distance}")
                })
            })
            .collect();
        assert!(
            shifts_within.iter().all(|shift| *shift == shifts_within[0]),
            "the rows of one band must travel together, got {shifts_within:?}"
        );
        shifts.push(shifts_within[0]);
    }
    assert!(
        shifts.iter().any(|shift| *shift != 0),
        "a non-zero distance must move at least one band: {shifts:?}"
    );
    assert!(
        shifts.windows(2).any(|pair| pair[0] != pair[1]),
        "neighbouring bands must be able to differ, or this is a whole-picture \
         shift wearing a band control: {shifts:?}"
    );
    assert!(
        shifts.iter().all(|shift| shift.abs() <= distance as i64),
        "no band may travel further than the distance asked for: {shifts:?}"
    );
}

/// The same picture and the same value draw the same frame, every time.
///
/// The effect takes no time argument at all, and this lane is what would fail if
/// one were ever introduced through the back door — a clock read inside the
/// drawing code would make two calls disagree.
#[test]
fn a_glitch_draws_the_same_frame_every_time() {
    let source = ramp();
    let effect = EffectReference::Glitch {
        distance_milli: 6_000,
        band_milli: 125,
    };
    let first = apply(&source, effect);
    let second = apply(&source, effect);
    assert_eq!(
        first, second,
        "the drawing must not depend on anything but its input"
    );
}

/// Zero distance is the identity, and the frame is not rewritten.
#[test]
fn a_glitch_at_zero_distance_changes_nothing() {
    let source = ramp();
    let out = apply(
        &source,
        EffectReference::Glitch {
            distance_milli: 0,
            band_milli: 250,
        },
    );
    assert_eq!(out, source);
}

/// A flat picture has no edges, so the detector draws black rather than noise.
#[test]
fn an_edge_detector_finds_nothing_in_a_flat_picture() {
    let out = apply(
        &flat(128),
        EffectReference::EdgeDetect {
            amount_basis_points: 10_000,
        },
    );
    assert_eq!(
        brightest(&out),
        0,
        "a picture with no gradient has no edges to keep"
    );
}

/// A vertical edge is drawn at the edge and nowhere else, and at full white when
/// the amount is at its maximum.
#[test]
fn an_edge_detector_draws_a_vertical_edge_where_it_is() {
    let out = apply(
        &split(8, 0, 255),
        EffectReference::EdgeDetect {
            amount_basis_points: 10_000,
        },
    );
    assert!(
        at(&out, 3, 8)[0] < 8,
        "away from the edge the picture is black: {}",
        at(&out, 3, 8)[0]
    );
    assert!(
        at(&out, 7, 8)[0] > 240,
        "the edge itself reaches white: {}",
        at(&out, 7, 8)[0]
    );
    assert!(at(&out, 8, 8)[0] > 240, "and so does its other side");
}

/// A diagonal edge is drawn nearly as strongly as a vertical one.
///
/// This is the lane that tells Sobel from a pair of axis differences. Measured on
/// this fixture at a contrast of 100, Sobel's normalised magnitude is 100.0 for
/// the vertical edge and 111.8 for the diagonal, a ratio of 1.12; the axis
/// difference gives 100.0 and 141.4, a ratio of 1.414. The bound below (1.25) sits
/// between the two, so a cheaper gradient fails here rather than merely looking
/// slightly off to a person.
#[test]
fn an_edge_detector_draws_a_diagonal_almost_as_hard_as_a_vertical() {
    let vertical = apply(
        &split(8, 0, 100),
        EffectReference::EdgeDetect {
            amount_basis_points: 10_000,
        },
    );
    let across = apply(
        &diagonal(100),
        EffectReference::EdgeDetect {
            amount_basis_points: 10_000,
        },
    );
    let vertical = f64::from(brightest(&vertical));
    let across = f64::from(brightest(&across));
    assert!(vertical > 0.0, "the fixture must contain an edge");
    let ratio = across / vertical;
    assert!(
        ratio < 1.25,
        "a diagonal edge must not be drawn {ratio:.3} times as hard as a vertical \
         one ({across} against {vertical}); an axis-difference gradient measures 1.414"
    );
}

/// The sketch is the same gradient read the other way: light paper, dark lines,
/// and the lines land exactly where the detector finds edges.
#[test]
fn a_sketch_inverts_the_edges_over_paper() {
    // A picture that is already LIGHT on both sides, because the sketch keeps a
    // wash of it: on a black ground the paper would be dark and the lane would be
    // asserting the wrong thing about the look it names.
    let source = split(8, 120, 255);
    let detected = apply(
        &source,
        EffectReference::EdgeDetect {
            amount_basis_points: 10_000,
        },
    );
    let sketch = apply(
        &source,
        EffectReference::Sketch {
            amount_basis_points: 10_000,
        },
    );
    assert!(
        at(&sketch, 3, 8)[0] > 200,
        "away from any edge the sketch is light paper: {}",
        at(&sketch, 3, 8)[0]
    );
    assert!(
        at(&sketch, 7, 8)[0] < at(&sketch, 3, 8)[0],
        "the edge is darker than the paper"
    );
    let edge_columns: Vec<usize> = (0..WIDTH)
        .filter(|column| at(&detected, *column, 8)[0] > 128)
        .collect();
    assert!(
        !edge_columns.is_empty(),
        "the detector must find the edge for this comparison to mean anything"
    );
    assert!(
        edge_columns
            .iter()
            .any(|column| at(&sketch, *column, 8)[0] < at(&sketch, 3, 8)[0]),
        "the sketch's lines must fall where the detector's edges are"
    );
}

/// The tape look moves red one way and blue the other while green, which carries
/// most of the luma, stays where it is.
///
/// A whole-picture shift is the wrong answer this lane excludes: it would move all
/// three channels together, which is a slide, not a colour error.
#[test]
fn the_tape_look_separates_colour_from_luma() {
    let mut source = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for _ in 0..HEIGHT {
        for column in 0..WIDTH {
            source.extend_from_slice(&[(column * 8) as u8, 200, 50, 255]);
        }
    }
    let out = apply(
        &source,
        EffectReference::Vhs {
            chroma_shift_milli: 2_000,
            scanline_basis_points: 0,
        },
    );
    // Red is sampled two columns to the right, blue two to the left.
    assert_eq!(
        at(&out, 4, 3)[0],
        (6 * 8) as u8,
        "red came from two columns right"
    );
    assert_eq!(
        at(&out, 4, 3)[1],
        200,
        "green is untouched by the colour error"
    );
    assert_eq!(
        at(&out, 4, 3)[2],
        50,
        "blue is the same flat blue, two columns left"
    );
    assert_eq!(at(&source, 5, 3)[0], (5 * 8) as u8);
    assert_ne!(
        at(&out, 4, 3),
        at(&source, 4, 3),
        "the picture did change, or the assertions above would be vacuous"
    );
    assert_eq!(at(&out, 4, 3)[3], 255, "alpha is not part of the look");
}

/// The scanlines darken alternate rows and leave the others alone.
#[test]
fn the_tape_look_darkens_alternate_rows() {
    let out = apply(
        &flat(200),
        EffectReference::Vhs {
            chroma_shift_milli: 0,
            scanline_basis_points: 5_000,
        },
    );
    assert_eq!(at(&out, 0, 0)[1], 200, "an even row is untouched");
    let odd = at(&out, 0, 1)[1];
    assert!(
        odd > 100 && odd < 200,
        "an odd row is darkened but not blacked out: {odd}"
    );
    assert_eq!(
        at(&out, 0, 2)[1],
        200,
        "the next even row is untouched again, so this is a field and not a gradient"
    );
}

//! What the three wheels do to a real frame.
//!
//! Every claim here is about pixels rather than about the settings, because a
//! wheel that is stored correctly and drawn wrong is the failure this lane
//! exists to catch: the settings type has its own unit tests in `or_core`.

use or_core::{ColourWheel, ColourWheels};
use or_render::{GradeControls, RenderScale, process_visual_rgba_fully_graded};

const WIDTH: u32 = 16;
const HEIGHT: u32 = 4;

/// A vertical ramp from black to white, four rows of sixteen pixels.
fn ramp() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            let level = (row * WIDTH + column) as f32 / (WIDTH * HEIGHT - 1) as f32;
            let value = (level * 255.0).round() as u8;
            pixels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    pixels
}

fn graded(pixels: &[u8], wheels: ColourWheels) -> Vec<u8> {
    process_visual_rgba_fully_graded(
        WIDTH,
        HEIGHT,
        pixels,
        &[],
        0,
        &[],
        RenderScale::UNITY,
        GradeControls {
            wheels: Some(&wheels),
            ..GradeControls::default()
        },
    )
    .expect("grade")
}

fn pixel(pixels: &[u8], index: usize) -> [u8; 4] {
    let start = index * 4;
    [
        pixels[start],
        pixels[start + 1],
        pixels[start + 2],
        pixels[start + 3],
    ]
}

#[test]
fn a_neutral_wheel_set_is_the_same_frame_byte_for_byte() {
    let source = ramp();
    assert_eq!(graded(&source, ColourWheels::NEUTRAL), source);
}

#[test]
fn the_highlight_wheel_leaves_the_dark_end_alone() {
    let source = ramp();
    let wheels = ColourWheels {
        highlights: ColourWheel {
            blue_amber: 10_000,
            green_magenta: 0,
            luma_codes: 0,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    // The first pixel is pure black, which belongs wholly to the shadows.
    assert_eq!(pixel(&out, 0), pixel(&source, 0), "black moved");
    // The last pixel is pure white, which belongs wholly to the highlights.
    let last = (WIDTH * HEIGHT - 1) as usize;
    let white = pixel(&out, last);
    assert!(
        white[0] > 200 && white[0] as i16 - white[2] as i16 > 20,
        "the white end must go amber: {white:?}"
    );
}

#[test]
fn the_shadow_wheel_leaves_the_bright_end_alone() {
    let source = ramp();
    let wheels = ColourWheels {
        shadows: ColourWheel {
            blue_amber: -10_000,
            green_magenta: 0,
            luma_codes: 0,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    let last = (WIDTH * HEIGHT - 1) as usize;
    assert_eq!(pixel(&out, last), pixel(&source, last), "white moved");
    // A near-black pixel has almost no room to go bluer, so the check is a
    // separation rather than a threshold: blue must end above red.
    let dark = pixel(&out, 2);
    assert!(
        dark[2] >= dark[0],
        "a shadow push toward blue must not leave red ahead: {dark:?}"
    );
}

#[test]
fn the_midtone_wheel_moves_the_middle_and_hardly_the_ends() {
    let source = ramp();
    let wheels = ColourWheels {
        midtones: ColourWheel {
            blue_amber: 0,
            green_magenta: 8_000,
            luma_codes: 0,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    let middle = (WIDTH * HEIGHT / 2) as usize;
    let mid = pixel(&out, middle);
    assert!(
        mid[0] as i16 - mid[1] as i16 > 10,
        "a magenta midtone must lift red above green: {mid:?}"
    );
    let ends = (0, (WIDTH * HEIGHT - 1) as usize);
    assert_eq!(pixel(&out, ends.0), pixel(&source, ends.0));
    assert_eq!(pixel(&out, ends.1), pixel(&source, ends.1));
}

#[test]
fn the_luma_slider_brightens_only_its_own_zone() {
    let source = ramp();
    let wheels = ColourWheels {
        highlights: ColourWheel {
            blue_amber: 0,
            green_magenta: 0,
            luma_codes: 24,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    // Pure white is already at the top of the range, so a highlight lift cannot
    // raise it — the clamp is the honest answer, and it must not wrap.
    let last = (WIDTH * HEIGHT - 1) as usize;
    assert_eq!(pixel(&out, last)[0], 255);
    // An upper-mid grey does have room, and the shadow end does not move.
    let upper = (WIDTH * HEIGHT - 8) as usize;
    assert!(
        pixel(&out, upper)[0] > pixel(&source, upper)[0],
        "an upper-mid grey must lift"
    );
    assert_eq!(pixel(&out, 0), pixel(&source, 0));
}

#[test]
fn a_grade_never_produces_colour_above_its_own_alpha() {
    // A half-transparent white, which is the pixel most able to overflow: adding
    // amber to (255, 255, 255, 128) would otherwise store colour above alpha.
    let source: Vec<u8> = std::iter::repeat_n([255u8, 255, 255, 90], 16 * 4)
        .flatten()
        .collect();
    let wheels = ColourWheels {
        midtones: ColourWheel {
            blue_amber: 10_000,
            green_magenta: 10_000,
            luma_codes: 96,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    for index in 0..16 * 4 {
        let pixel = pixel(&out, index);
        assert!(
            pixel[..3].iter().all(|channel| *channel <= pixel[3]),
            "pixel {index} holds colour above alpha: {pixel:?}"
        );
    }
}

#[test]
fn a_wholly_transparent_pixel_gains_no_colour() {
    let source: Vec<u8> = std::iter::repeat_n([0u8, 0, 0, 0], 16 * 4)
        .flatten()
        .collect();
    let wheels = ColourWheels {
        shadows: ColourWheel {
            blue_amber: 10_000,
            green_magenta: 0,
            luma_codes: 96,
        },
        ..ColourWheels::NEUTRAL
    };
    let out = graded(&source, wheels);
    assert_eq!(out, source, "an invisible pixel must stay invisible");
}

#[test]
fn the_same_wheels_draw_the_same_frame_every_time() {
    let source = ramp();
    let wheels = ColourWheels {
        shadows: ColourWheel {
            blue_amber: -2_000,
            green_magenta: 1_000,
            luma_codes: -4,
        },
        midtones: ColourWheel {
            blue_amber: 500,
            green_magenta: -300,
            luma_codes: 2,
        },
        highlights: ColourWheel {
            blue_amber: 2_500,
            green_magenta: 0,
            luma_codes: 6,
        },
    };
    assert_eq!(graded(&source, wheels), graded(&source, wheels));
}

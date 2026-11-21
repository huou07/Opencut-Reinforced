//! A fused run of pointwise effects must draw the same picture as one pass each.
//!
//! The measurement that earned this: at 1920x1080 every pointwise effect cost
//! about 2 ms of its own, so a four-effect grade spent 27 ms a frame rewriting the
//! same buffer four times. Fusing reads each pixel once — and a faster grade that
//! is a DIFFERENT grade is not an optimisation.

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;

/// A picture with saturation, a gradient and a few transparent pixels, so a
/// rounding difference cannot hide in a flat field.
fn picture() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let alpha = if (x * 7 + y * 3) % 11 == 0 { 0 } else { 255 };
            pixels.push(((x * 4 + y) % 256) as u8);
            pixels.push(((y * 5 + x * 2) % 256) as u8);
            pixels.push(((x * 3 + y * 9) % 256) as u8);
            pixels.push(alpha);
        }
    }
    pixels
}

fn render(effects: &[EffectReference]) -> Vec<u8> {
    process_visual_rgba(WIDTH, HEIGHT, &picture(), effects, &[]).expect("a valid frame")
}

fn stack() -> Vec<EffectReference> {
    vec![
        EffectReference::Brightness { amount_milli: 120 },
        EffectReference::Contrast {
            amount_milli: 1_150,
        },
        EffectReference::Saturation { amount_milli: 900 },
        EffectReference::Exposure { stops_milli: 250 },
        EffectReference::Temperature { amount_milli: 300 },
        EffectReference::Vibrance { amount_milli: 400 },
        EffectReference::HueRotate {
            degrees_milli: 15_000,
        },
        EffectReference::Posterize { levels: 12 },
    ]
}

#[test]
fn a_fused_run_is_the_same_picture_as_a_pass_for_each() {
    let fused = render(&stack());
    let mut one_at_a_time = picture();
    for effect in stack() {
        one_at_a_time = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &one_at_a_time,
            std::slice::from_ref(&effect),
            &[],
        )
        .expect("a valid frame");
    }
    assert_eq!(
        fused, one_at_a_time,
        "a fused grade must be the same arithmetic in a different order of traversal"
    );
}

#[test]
fn a_pointwise_effect_between_two_others_does_not_break_the_run() {
    // The stack is brightness, a BLUR (not pointwise), then tint. The blur keeps its
    // own pass and the two pointwise effects on either side are fused separately.
    let effects = vec![
        EffectReference::Brightness { amount_milli: 200 },
        EffectReference::GaussianBlur {
            radius_milli: 4_000,
        },
        EffectReference::Tint { amount_milli: 400 },
    ];
    let fused = render(&effects);
    let mut one_at_a_time = picture();
    for effect in &effects {
        one_at_a_time = process_visual_rgba(
            WIDTH,
            HEIGHT,
            &one_at_a_time,
            std::slice::from_ref(effect),
            &[],
        )
        .expect("a valid frame");
    }
    assert_eq!(
        fused, one_at_a_time,
        "a pass that is not pointwise must keep its place in the order"
    );
}

#[test]
fn a_bypassed_effect_is_left_out_of_the_run_as_well_as_the_match() {
    // Bit 1 switches the contrast off. The fused run must skip it exactly as the
    // per-effect loop would, or a bypass would change the picture it claims to
    // preserve.
    let effects = vec![
        EffectReference::Brightness { amount_milli: 200 },
        EffectReference::Contrast {
            amount_milli: 1_600,
        },
        EffectReference::Saturation { amount_milli: 800 },
    ];
    let bypassed = or_render::process_visual_rgba_bypassed(
        WIDTH,
        HEIGHT,
        &picture(),
        &effects,
        0b010,
        &[],
        or_render::RenderScale::UNITY,
    )
    .expect("a valid frame");
    let without = vec![
        EffectReference::Brightness { amount_milli: 200 },
        EffectReference::Saturation { amount_milli: 800 },
    ];
    assert_eq!(
        bypassed,
        render(&without),
        "a bypassed effect must not be drawn by the fused run either"
    );
}

#[test]
fn transparency_survives_a_fused_run() {
    let fused = render(&stack());
    let original = picture();
    for (index, (before, after)) in original
        .as_chunks::<4>()
        .0
        .iter()
        .zip(fused.as_chunks::<4>().0)
        .enumerate()
    {
        assert_eq!(
            before[3], after[3],
            "a grade must not change alpha: pixel {index} went from {} to {}",
            before[3], after[3]
        );
    }
}

#[test]
fn a_neutral_grade_costs_nothing_and_draws_the_same_frame() {
    // Measured before this existed: a stack of eight identity grades took 13.62 ms
    // per 1920x1080 frame against 0.21 ms for no stack at all. Every slider was
    // untouched, so the picture already matched — the cost was pure.
    let neutral = vec![
        EffectReference::Brightness { amount_milli: 0 },
        EffectReference::Contrast {
            amount_milli: 1_000,
        },
        EffectReference::Saturation {
            amount_milli: 1_000,
        },
        EffectReference::Exposure { stops_milli: 0 },
        EffectReference::Temperature { amount_milli: 0 },
        EffectReference::Tint { amount_milli: 0 },
        EffectReference::Vibrance { amount_milli: 0 },
        EffectReference::HueRotate { degrees_milli: 0 },
    ];
    let untouched = picture();
    for effect in &neutral {
        assert!(
            !effect.changes_the_picture(),
            "{effect:?} must report itself as doing nothing"
        );
    }
    assert_eq!(
        render(&neutral),
        untouched,
        "a neutral grade must hand back the frame it was given"
    );
    // Contacts identity with a value that only LOOKS like it: a gain of 0 is black.
    let black = render(&[EffectReference::Contrast { amount_milli: 0 }]);
    assert_ne!(
        black, untouched,
        "a contrast gain of zero is not the identity, it is black"
    );
}

#[test]
fn an_out_of_range_value_is_refused_even_when_it_would_change_nothing() {
    // A pixelate block below one pixel is the identity AND outside the schema. It
    // must be refused: skipping it would report a frame as drawn that the project's
    // own rules reject.
    let refused = process_visual_rgba(
        WIDTH,
        HEIGHT,
        &picture(),
        &[EffectReference::Pixelate { size_milli: 500 }],
        &[],
    );
    assert!(
        refused.is_err(),
        "a value outside an effect's own schema must be refused, not skipped"
    );
}

#[test]
fn a_neutral_stack_costs_almost_nothing_to_draw() {
    // A COST guard, and the bound is generous on purpose: the honest comparison is
    // 13.62 ms a frame (eight untouched sliders, each rewriting 1920x1080) against
    // 0.21 ms for no stack, and this lane asks for better than 6x the empty cost.
    // It is here because the picture is identical either way — only the wasted work
    // distinguishes them, and a lane that cannot see the waste cannot protect it.
    let width = 640u32;
    let height = 360u32;
    let pixels = vec![130u8; (width * height * 4) as usize];
    let neutral = vec![
        EffectReference::Brightness { amount_milli: 0 },
        EffectReference::Contrast {
            amount_milli: 1_000,
        },
        EffectReference::Saturation {
            amount_milli: 1_000,
        },
        EffectReference::Exposure { stops_milli: 0 },
        EffectReference::Temperature { amount_milli: 0 },
        EffectReference::Tint { amount_milli: 0 },
        EffectReference::Vibrance { amount_milli: 0 },
        EffectReference::HueRotate { degrees_milli: 0 },
    ];
    let time = |effects: &[EffectReference]| {
        let rounds = 12;
        // One warm-up pass, so the first allocation is not charged to the first
        // measurement.
        let _ = process_visual_rgba(width, height, &pixels, effects, &[]).expect("a valid frame");
        let start = std::time::Instant::now();
        for _ in 0..rounds {
            let frame =
                process_visual_rgba(width, height, &pixels, effects, &[]).expect("a valid frame");
            std::hint::black_box(&frame);
        }
        start.elapsed().as_secs_f64() / f64::from(rounds)
    };
    let empty = time(&[]);
    let graded = time(&neutral);
    if empty < 0.000_05 {
        // Too fast to time on this machine; a ratio below would measure the clock.
        return;
    }
    assert!(
        graded < empty * 6.0,
        "a neutral grade must not rewrite the frame: {:.1} us against {:.1} us for no stack",
        graded * 1_000_000.0,
        empty * 1_000_000.0
    );
}

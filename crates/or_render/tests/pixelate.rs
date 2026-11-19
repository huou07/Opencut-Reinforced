//! The pixelate look: blocks, the average, and the alpha channel.
//!
//! The discriminating facts are the ones the two wrong implementations get
//! wrong. A corner sample makes a block's colour depend on the grid's phase, so
//! a subject moving one pixel repaints every block; a nearest-neighbour copy of
//! a block's first pixel has the same defect. And an implementation that
//! averaged only the colour channels would leave a matte pass with sharp edges on
//! exactly the channel a compositor reads.

use or_core::EffectReference;
use or_render::process_visual_rgba;

const WIDTH: usize = 8;
const HEIGHT: usize = 8;

/// A picture where every pixel's red is its column and green is its row, so a
/// block's average is computable by hand.
fn gradient() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            pixels.push((column * 4) as u8);
            pixels.push((row * 4) as u8);
            pixels.push(40);
            pixels.push(255);
        }
    }
    pixels
}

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

/// A block is one flat colour, and that colour is the MEAN of what it covered.
#[test]
fn a_block_becomes_the_average_of_what_it_covered() {
    let out = apply(&gradient(), EffectReference::Pixelate { size_milli: 4_000 });
    // Two blocks across and two down, each 4x4.
    assert_eq!(
        at(&out, 3, 3),
        at(&out, 0, 0),
        "every pixel of the first block is one colour"
    );
    assert_eq!(
        at(&out, 4, 4),
        at(&out, 7, 7),
        "and every pixel of the second is another"
    );
    // Columns 0..3 carry red 0, 4, 8, 12 -> mean 6. Rows likewise for green.
    assert_eq!(
        at(&out, 0, 0),
        [6, 6, 40, 255],
        "the block's colour is the mean of what it covered"
    );
    // The second block spans 4..7: red 16, 20, 24, 28 -> mean 22.
    assert_eq!(at(&out, 4, 4), [22, 22, 40, 255]);
}

/// Moving the picture by one pixel must not repaint every block.
///
/// The average is continuous in the input, where a corner sample is not: a
/// quarter of one block's columns moved up by one gradient step moves the mean by
/// exactly that step, not to an unrelated value.
#[test]
fn a_one_pixel_shift_moves_a_block_by_a_step_rather_than_repainting_it() {
    let pixels = gradient();
    let shifted: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0].saturating_add(4), pixel[1], pixel[2], pixel[3]])
        .collect();
    let effect = EffectReference::Pixelate { size_milli: 4_000 };
    let before = apply(&pixels, effect);
    let after = apply(&shifted, effect);
    let moved = i32::from(at(&after, 0, 0)[0]) - i32::from(at(&before, 0, 0)[0]);
    assert_eq!(
        moved,
        4,
        "one column of four is a quarter of the block, so the mean moves by one \
         step of the gradient: {} -> {}",
        at(&before, 0, 0)[0],
        at(&after, 0, 0)[0]
    );
}

/// The matte must pixelate with the picture, or a composited block keeps a sharp
/// edge on the one channel a compositor reads.
#[test]
fn the_alpha_channel_is_averaged_with_the_colour() {
    // Left half opaque, right half absent.
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    for row in 0..HEIGHT {
        for column in 0..WIDTH {
            let start = (row * WIDTH + column) * 4;
            pixels[start] = 200;
            pixels[start + 1] = 100;
            pixels[start + 2] = 50;
            pixels[start + 3] = if column < 4 { 255 } else { 0 };
        }
    }
    let out = apply(&pixels, EffectReference::Pixelate { size_milli: 4_000 });
    assert_eq!(at(&out, 0, 0)[3], 255, "a fully covered block stays opaque");
    assert_eq!(at(&out, 4, 0)[3], 0, "an absent block stays absent");

    // And a block straddling the boundary averages: half of it is covered.
    let straddle = apply(&pixels, EffectReference::Pixelate { size_milli: 8_000 });
    let middle = at(&straddle, 0, 0)[3];
    assert!(
        middle > 0 && middle < 255,
        "a block over the matte's edge is partly covered, not all or nothing: {middle}"
    );
    // Half of the columns are opaque, so the average is the halfway point.
    assert!(
        (middle as i32 - 128).abs() <= 2,
        "half-covered averages to about half: {middle}"
    );
}

/// One pixel is the identity a person gets by dragging the slider to its left
/// end, and anything smaller is refused before it reaches the renderer.
///
/// The first version of this lane asked for `size_milli: 500` and got
/// `InvalidVideoSettings`: the effect's own schema (`parameters()`, min 1 000)
/// rejects it, and `process_visual_rgba` validates against that schema. The lane
/// was testing a state a project cannot hold. The pair of assertions is what
/// states the real contract — the smallest LEGAL block changes nothing, and the
/// illegal one cannot be expressed.
#[test]
fn one_pixel_changes_nothing_and_a_smaller_block_cannot_be_expressed() {
    let pixels = gradient();
    let out = apply(&pixels, EffectReference::Pixelate { size_milli: 1_000 });
    assert_eq!(
        out, pixels,
        "a one-pixel block averages each pixel with itself"
    );

    let refused = process_visual_rgba(
        WIDTH as u32,
        HEIGHT as u32,
        &pixels,
        &[EffectReference::Pixelate { size_milli: 500 }],
        &[],
    );
    assert!(
        refused.is_err(),
        "a sub-pixel block is outside the schema and must not render"
    );
}

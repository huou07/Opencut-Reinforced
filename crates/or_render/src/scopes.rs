//! The three scopes a colourist reads:
//! a histogram, a waveform and a vectorscope.
//!
//! A scope is not a decoration. A histogram says how the levels are distributed
//! and whether a channel is clipping; a waveform says *where* on the picture a
//! level sits, which a histogram cannot; a vectorscope says which hues are
//! present and how saturated they are, which neither of the other two shows. The
//! three answer three different questions, so all three are computed from one
//! frame in one pass rather than three.
//!
//! Every statistic here is taken from the **finished** picture — what the viewer
//! shows and what an export would encode — not from a layer's source. A scope
//! that measured a source would tell a person about footage rather than about the
//! grade, and the grade is the thing being adjusted.
//!
//! Alpha is ignored rather than folded in. A transparent pixel contributes
//! nothing to the picture, so counting its colour would make a masked layer's
//! scope disagree with the frame beside it. A pixel is counted only where it is
//! visible.

/// The number of levels an 8-bit channel can take.
pub const LEVELS: usize = 256;

/// The number of columns a waveform is reduced to.
///
/// 256 columns is one per source column of an SD frame and an average of eight of
/// a 1080p one. More would draw detail the panel cannot show at 300 px wide; fewer
/// would hide a vertical clipping line, which is exactly what a waveform is for.
pub const WAVEFORM_COLUMNS: usize = 256;

/// The number of luma bands a waveform column is split into.
///
/// Half the levels, because a waveform drawn at 300 px tall cannot separate 256
/// bands and the pairing halves the buffer.
pub const WAVEFORM_BANDS: usize = 128;

/// The vectorscope's resolution per axis.
///
/// 64×64 cells over the full CbCr square: one cell is 4 code values of chroma,
/// which is finer than the eye and coarse enough that a 1080p frame fills the
/// buffer sparsely instead of saturating every cell.
pub const VECTORSCOPE_SIZE: usize = 64;

/// One frame's scopes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scopes {
    /// How many visible pixels fell in each luma level.
    pub luma: Vec<u32>,
    pub red: Vec<u32>,
    pub green: Vec<u32>,
    pub blue: Vec<u32>,
    /// `columns * bands` counts, column-major: the luma distribution of each
    /// vertical slice of the picture. This is what makes a waveform different
    /// from a histogram — a bright object on the left and a bright object on the
    /// right produce the same histogram and different waveforms.
    pub waveform: Vec<u32>,
    /// `size * size` counts, row-major over (Cb, Cr).
    pub vectorscope: Vec<u32>,
    /// How many pixels were counted. Zero means nothing visible, and every scope
    /// is then empty rather than misleadingly flat at zero.
    pub pixels: u32,
}

impl Scopes {
    /// An all-zero scope of the standard shape, for a frame that has not been
    /// published yet.
    pub fn empty() -> Self {
        Self {
            luma: vec![0; LEVELS],
            red: vec![0; LEVELS],
            green: vec![0; LEVELS],
            blue: vec![0; LEVELS],
            waveform: vec![0; WAVEFORM_COLUMNS * WAVEFORM_BANDS],
            vectorscope: vec![0; VECTORSCOPE_SIZE * VECTORSCOPE_SIZE],
            pixels: 0,
        }
    }

    /// The level that holds the most visible pixels, and how many.
    ///
    /// A tie answers the **highest** level, deliberately: a picture that is half
    /// black and half white has two equally populated bins, and reporting the
    /// black one would let a panel draw its marker at the left while the eye sees
    /// the brightest thing on screen. `max_by_key` returning the last maximum is
    /// what gives that answer, and the test pins it so a refactor cannot quietly
    /// change which end of the scale a tie names.
    pub fn luma_peak(&self) -> (usize, u32) {
        self.luma
            .iter()
            .enumerate()
            .max_by_key(|(_, count)| **count)
            .map_or((0, 0), |(level, count)| (level, *count))
    }

    /// How many visible pixels sit at the top or bottom of the range.
    ///
    /// Clipping is a count rather than a flag: a single specular highlight at 255
    /// is not a clipped picture, and ten thousand pixels are.
    pub fn clipped(&self) -> (u32, u32) {
        let low = self.luma[0];
        let high = self.luma[LEVELS - 1];
        (low, high)
    }
}

/// The rec.601 luma of an 8-bit RGB triple, which is the luma a scope shows.
///
/// Rec.601 rather than rec.709 because the frame is 8-bit sRGB video in this
/// project and the scope has to agree with the waveform the export measures; a
/// scope that used a different weighting would show a green object at a different
/// level than the encoded file does.
#[inline]
pub fn luma_of(red: u8, green: u8, blue: u8) -> u8 {
    // Integer arithmetic: rec.601's 0.299/0.587/0.114 scaled by 1024, then
    // rounded. The weights sum to exactly 1024, so white is 255 and not 249 —
    // a scope that could not reach its own ceiling would report every clipped
    // highlight as unclipped.
    let value = 306 * u32::from(red) + 601 * u32::from(green) + 117 * u32::from(blue);
    ((value + 512) / 1024).min(255) as u8
}

/// The BT.601 chroma of an 8-bit RGB triple, as (Cb, Cr) in code values.
#[inline]
pub fn chroma_of(red: u8, green: u8, blue: u8) -> (i32, i32) {
    let (r, g, b) = (i32::from(red), i32::from(green), i32::from(blue));
    let y = (299 * r + 587 * g + 114 * b) / 1000;
    (
        ((b - y) * 1000 / 1772).clamp(-128, 127),
        ((r - y) * 1000 / 1402).clamp(-128, 127),
    )
}

/// Computes all three scopes from one RGBA frame in a single pass.
///
/// `width` and `height` describe `pixels`, which must be `width * height * 4`
/// bytes of straight (non-premultiplied) RGBA. A frame of the wrong length is an
/// error rather than a partial measurement, because a scope that silently measured
/// the first third of a picture would look entirely plausible and be wrong.
pub fn measure(width: u32, height: u32, pixels: &[u8]) -> Result<Scopes, &'static str> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or("the frame's dimensions overflow")?;
    if pixels.len() != expected {
        return Err("the frame's length does not match its dimensions");
    }
    if width == 0 || height == 0 {
        return Ok(Scopes::empty());
    }
    let mut scopes = Scopes::empty();
    let columns = WAVEFORM_COLUMNS.min(width as usize);
    let mut counted = 0u32;
    for row in 0..height as usize {
        for column in 0..width as usize {
            let index = (row * width as usize + column) * 4;
            let alpha = pixels[index + 3];
            if alpha == 0 {
                continue;
            }
            let red = pixels[index];
            let green = pixels[index + 1];
            let blue = pixels[index + 2];
            let luma = luma_of(red, green, blue);
            scopes.luma[luma as usize] += 1;
            scopes.red[red as usize] += 1;
            scopes.green[green as usize] += 1;
            scopes.blue[blue as usize] += 1;
            // The waveform column is this pixel's horizontal position scaled into
            // the reduced grid. A 1080p frame averages eight columns per cell,
            // which is what keeps a thin bright line visible as a taller bar
            // rather than being lost between cells.
            let waveform_column = if width as usize <= columns {
                column
            } else {
                column * columns / width as usize
            };
            let band = luma as usize * WAVEFORM_BANDS / LEVELS;
            let band = band.min(WAVEFORM_BANDS - 1);
            scopes.waveform[waveform_column * WAVEFORM_BANDS + band] += 1;
            let (cb, cr) = chroma_of(red, green, blue);
            // Both axes run -128..127 and are scaled into the grid so that the
            // centre cell is neutral grey.
            let cell_x = ((cb + 128) * VECTORSCOPE_SIZE as i32 / 256)
                .clamp(0, VECTORSCOPE_SIZE as i32 - 1) as usize;
            let cell_y = ((cr + 128) * VECTORSCOPE_SIZE as i32 / 256)
                .clamp(0, VECTORSCOPE_SIZE as i32 - 1) as usize;
            scopes.vectorscope[cell_y * VECTORSCOPE_SIZE + cell_x] += 1;
            counted += 1;
        }
    }
    scopes.pixels = counted;
    Ok(scopes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, colour: [u8; 4]) -> Vec<u8> {
        std::iter::repeat_n(colour, (width * height) as usize)
            .flatten()
            .collect()
    }

    #[test]
    fn a_flat_frame_lands_in_one_level_and_one_vectorscope_cell() {
        let scopes = measure(8, 8, &frame(8, 8, [128, 128, 128, 255])).expect("measured");
        assert_eq!(scopes.pixels, 64);
        assert_eq!(scopes.luma_peak(), (128, 64));
        // A neutral grey has zero chroma, so everything sits in the centre cell.
        let centre = VECTORSCOPE_SIZE / 2;
        let index = centre * VECTORSCOPE_SIZE + centre;
        assert_eq!(scopes.vectorscope[index], 64);
        assert_eq!(scopes.vectorscope.iter().sum::<u32>(), 64);
    }

    #[test]
    fn a_transparent_pixel_is_not_counted_at_all() {
        let scopes = measure(4, 4, &frame(4, 4, [255, 255, 255, 0])).expect("measured");
        assert_eq!(scopes.pixels, 0);
        assert_eq!(scopes.luma.iter().sum::<u32>(), 0);
        assert_eq!(scopes.waveform.iter().sum::<u32>(), 0);
        assert_eq!(scopes.vectorscope.iter().sum::<u32>(), 0);
    }

    #[test]
    fn a_partly_transparent_frame_counts_only_what_is_visible() {
        let mut pixels = frame(2, 2, [10, 20, 30, 0]);
        // One visible pixel among three invisible ones.
        pixels[0] = 10;
        pixels[1] = 20;
        pixels[2] = 30;
        pixels[3] = 255;
        let scopes = measure(2, 2, &pixels).expect("measured");
        assert_eq!(scopes.pixels, 1);
        assert_eq!(scopes.luma.iter().sum::<u32>(), 1);
    }

    #[test]
    fn pure_white_and_black_are_the_clipping_counts() {
        let mut pixels = frame(4, 2, [0, 0, 0, 255]);
        // Four of the eight pixels at white.
        for pixel in 0..4 {
            let index = pixel * 4;
            pixels[index] = 255;
            pixels[index + 1] = 255;
            pixels[index + 2] = 255;
        }
        let scopes = measure(4, 2, &pixels).expect("measured");
        assert_eq!(scopes.clipped(), (4, 4));
        // Two equally populated bins: the peak names the brighter one, so the
        // panel's marker lands where the eye is looking.
        assert_eq!(scopes.luma_peak(), (255, 4));
        assert_eq!(scopes.luma[0], 4);
    }

    #[test]
    fn a_column_of_bright_pixels_shows_in_that_column_only() {
        // A 256-wide frame whose right quarter is white and whose rest is black:
        // the histogram of this frame equals the histogram of the mirrored frame,
        // and the waveforms must not.
        let mut left = frame(256, 4, [0, 0, 0, 255]);
        let mut right = frame(256, 4, [0, 0, 0, 255]);
        for row in 0..4usize {
            for column in 0..64usize {
                let index = (row * 256 + column) * 4;
                left[index] = 255;
                left[index + 1] = 255;
                left[index + 2] = 255;
                let mirrored = 255 - column;
                let index = (row * 256 + mirrored) * 4;
                right[index] = 255;
                right[index + 1] = 255;
                right[index + 2] = 255;
            }
        }
        let measured_left = measure(256, 4, &left).expect("measured");
        let measured_right = measure(256, 4, &right).expect("measured");
        assert_eq!(measured_left.luma, measured_right.luma, "same histogram");
        assert_ne!(
            measured_left.waveform, measured_right.waveform,
            "a waveform says where a level sits, so mirroring the picture must move it"
        );
        // The bright band sits in the low columns on the left and the high ones on
        // the right, which is the claim the panel draws.
        let top_band = WAVEFORM_BANDS - 1;
        let left_first = measured_left.waveform[top_band];
        let left_last = measured_left.waveform[(WAVEFORM_COLUMNS - 1) * WAVEFORM_BANDS + top_band];
        assert_eq!(left_first, 4, "the left edge is white in the first picture");
        assert_eq!(left_last, 0, "the right edge is black in the first picture");
    }

    #[test]
    fn a_saturated_chroma_sits_away_from_the_vectorscope_centre() {
        let scopes = measure(2, 2, &frame(2, 2, [255, 0, 0, 255])).expect("measured");
        let centre = VECTORSCOPE_SIZE / 2;
        let centre_index = centre * VECTORSCOPE_SIZE + centre;
        assert_eq!(scopes.vectorscope[centre_index], 0, "red is not neutral");
        assert_eq!(scopes.vectorscope.iter().sum::<u32>(), 4);
        // Red has a positive Cr, so its cell is in the upper half of the grid.
        let occupied = scopes
            .vectorscope
            .iter()
            .position(|count| *count > 0)
            .expect("red is somewhere");
        assert!(
            occupied / VECTORSCOPE_SIZE >= centre,
            "a red pixel must sit at or above the neutral row"
        );
        assert_ne!(occupied, centre_index);
    }

    #[test]
    fn a_frame_whose_length_disagrees_with_its_size_is_refused() {
        assert!(measure(4, 4, &[0u8; 16]).is_err());
        assert!(measure(0, 0, &[]).is_ok());
    }

    #[test]
    fn luma_uses_the_weighting_the_export_uses() {
        // Rec.601: green dominates, blue contributes least.
        assert_eq!(luma_of(255, 0, 0), 76);
        assert_eq!(luma_of(0, 255, 0), 150);
        assert_eq!(luma_of(0, 0, 255), 29);
        assert_eq!(luma_of(255, 255, 255), 255);
        assert_eq!(luma_of(0, 0, 0), 0);
    }
}

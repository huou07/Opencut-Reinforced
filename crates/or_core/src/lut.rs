//! A colour lookup table: a grade someone else built, applied here.
//!
//! A LUT is how a look travels. A colourist grades a reference, exports a table
//! of `.cube` values, and every shot it is applied to lands in the same place —
//! which is why a film can look like one film across a hundred setups.
//!
//! Two forms exist and both are supported because both are used:
//!
//! * A **1D** table is one ramp per channel: an input level becomes an output
//!   level. It can bend tone and shift cast, and it cannot make a colour that is
//!   not on the ramp.
//! * A **3D** table is a cube of colours: the input's red, green and blue pick a
//!   cell and the table says what colour comes out. It can do everything a 1D
//!   table can and also push one hue without touching another, which is the whole
//!   reason a grade uses one.
//!
//! The parse is deliberately strict about the header and lenient about nothing
//! else: a LUT that half-loads is a picture that is half-graded, and a `.cube`
//! whose size disagrees with its own value count is a broken file rather than a
//! smaller table.

use serde::{Deserialize, Serialize};

/// The largest cube edge this build accepts.
///
/// A 65-point cube is 65³ = 274 625 entries, which is 3.3 MB of text and enough
/// for any delivery grade. Larger tables exist and would be a different storage
/// decision; refusing is honest, truncating would silently change the picture.
pub const MAX_LUT_SIZE: usize = 65;

/// The smallest cube edge. A 2-point cube is 8 colours and is still a LUT.
pub const MIN_LUT_SIZE: usize = 2;

/// The most entries a 1D table may hold.
pub const MAX_LUT_RAMP: usize = 65_536;

/// Why a LUT was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LutError {
    /// The file has no `TITLE`, `LUT_1D_SIZE` or `LUT_3D_SIZE` line.
    NoHeader,
    /// The declared size is outside what this build accepts.
    SizeOutOfRange,
    /// A value is not a number, or is not between 0 and 1.
    BadValue,
    /// The number of values does not match the declared size.
    CountMismatch,
    /// Both a 1D and a 3D size were declared.
    AmbiguousKind,
    /// A `DOMAIN_MIN`/`DOMAIN_MAX` pair is not increasing, or a domain is
    /// unsupported (this build applies tables whose input domain is 0..1).
    BadDomain,
}

impl LutError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoHeader => "LUT_NO_HEADER",
            Self::SizeOutOfRange => "LUT_SIZE_OUT_OF_RANGE",
            Self::BadValue => "LUT_BAD_VALUE",
            Self::CountMismatch => "LUT_COUNT_MISMATCH",
            Self::AmbiguousKind => "LUT_AMBIGUOUS_KIND",
            Self::BadDomain => "LUT_BAD_DOMAIN",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::NoHeader => {
                "A .cube file needs a LUT_1D_SIZE or LUT_3D_SIZE line before its values."
            }
            Self::SizeOutOfRange => "A LUT must be between 2 and 65 points on a side.",
            Self::BadValue => "Every LUT value must be a number between 0 and 1.",
            Self::CountMismatch => {
                "The number of values does not match the size the file declares."
            }
            Self::AmbiguousKind => {
                "A .cube file must declare either LUT_1D_SIZE or LUT_3D_SIZE, not both."
            }
            Self::BadDomain => {
                "This build applies LUTs whose input domain is 0 to 1; DOMAIN_MIN and DOMAIN_MAX must say so."
            }
        }
    }
}

/// One parsed table.
///
/// The values are held in the order the file lists them, which for a 3D cube is
/// red changing fastest, then green, then blue. That is the order `.cube`
/// specifies and the order a GPU upload wants, so nothing reorders on the way in
/// or the way out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lut {
    /// `values` has 3 × size entries: one red, green and blue output per node.
    Ramp1d { size: usize, values: Vec<f32> },
    /// `values` has 3 × size³ entries.
    Cube3d { size: usize, values: Vec<f32> },
}

impl Lut {
    pub fn size(&self) -> usize {
        match self {
            Self::Ramp1d { size, .. } | Self::Cube3d { size, .. } => *size,
        }
    }

    pub fn is_3d(&self) -> bool {
        matches!(self, Self::Cube3d { .. })
    }

    /// The number of values this table must hold.
    pub fn expected_values(&self) -> usize {
        match self {
            Self::Ramp1d { size, .. } => size.saturating_mul(3),
            Self::Cube3d { size, .. } => {
                let size = *size;
                size.saturating_mul(size)
                    .saturating_mul(size)
                    .saturating_mul(3)
            }
        }
    }

    /// Checks the table against its own declared size.
    pub fn validate(&self) -> Result<(), LutError> {
        let size = self.size();
        let limits = if self.is_3d() {
            (MIN_LUT_SIZE..=MAX_LUT_SIZE).contains(&size)
        } else {
            (MIN_LUT_SIZE..=MAX_LUT_RAMP).contains(&size)
        };
        if !limits {
            return Err(LutError::SizeOutOfRange);
        }
        let values = match self {
            Self::Ramp1d { values, .. } | Self::Cube3d { values, .. } => values,
        };
        if values.len() != self.expected_values() {
            return Err(LutError::CountMismatch);
        }
        if !values.iter().all(|value| (0.0..=1.0).contains(value)) {
            return Err(LutError::BadValue);
        }
        Ok(())
    }

    /// Reads the `.cube` text a LUT ships as.
    ///
    /// The format is a small line-oriented one: comment lines start with `#`, a
    /// `TITLE` is metadata, `DOMAIN_MIN`/`DOMAIN_MAX` describe the input range,
    /// one of `LUT_1D_SIZE`/`LUT_3D_SIZE` declares the table, and every following
    /// line is three numbers.
    pub fn parse_cube(text: &str) -> Result<Self, LutError> {
        let mut size_1d: Option<usize> = None;
        let mut size_3d: Option<usize> = None;
        let mut domain_min = [0.0f32; 3];
        let mut domain_max = [1.0f32; 3];
        let mut values: Vec<f32> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            let Some(head) = parts.next() else {
                continue;
            };
            match head {
                "TITLE" => continue,
                "LUT_1D_SIZE" => {
                    size_1d = Some(parse_size(parts.next())?);
                    continue;
                }
                "LUT_3D_SIZE" => {
                    size_3d = Some(parse_size(parts.next())?);
                    continue;
                }
                "DOMAIN_MIN" => {
                    domain_min = parse_domain_triple(parts)?;
                    continue;
                }
                "DOMAIN_MAX" => {
                    domain_max = parse_domain_triple(parts)?;
                    continue;
                }
                _ => {}
            }
            let red = parse_value(Some(head))?;
            let green = parse_value(parts.next())?;
            let blue = parse_value(parts.next())?;
            if parts.next().is_some() {
                return Err(LutError::BadValue);
            }
            values.extend_from_slice(&[red, green, blue]);
        }
        // A domain other than 0..1 would mean resampling the table to the frame's
        // range, which is a decision nobody made; refusing is honest.
        for channel in 0..3 {
            if domain_min[channel] != 0.0 || domain_max[channel] != 1.0 {
                return Err(LutError::BadDomain);
            }
        }
        match (size_1d, size_3d) {
            (Some(_), Some(_)) => Err(LutError::AmbiguousKind),
            (Some(size), None) => {
                let lut = Self::Ramp1d { size, values };
                lut.validate()?;
                Ok(lut)
            }
            (None, Some(size)) => {
                let lut = Self::Cube3d { size, values };
                lut.validate()?;
                Ok(lut)
            }
            (None, None) => Err(LutError::NoHeader),
        }
    }

    /// Writes the table back as the `.cube` text it came from.
    ///
    /// A LUT travels as text, and a project that stored only the numbers would
    /// need a second format to hand one to another tool. Six decimals keeps a
    /// 10-bit grade exact and the file readable.
    pub fn to_cube(&self, title: &str) -> String {
        let mut text = String::new();
        text.push_str(&format!("TITLE \"{title}\"\n"));
        match self {
            Self::Ramp1d { size, .. } => text.push_str(&format!("LUT_1D_SIZE {size}\n")),
            Self::Cube3d { size, .. } => text.push_str(&format!("LUT_3D_SIZE {size}\n")),
        }
        text.push_str("DOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n");
        text.push('\n');
        let values = match self {
            Self::Ramp1d { values, .. } | Self::Cube3d { values, .. } => values,
        };
        for triple in values.as_chunks::<3>().0 {
            text.push_str(&format!(
                "{:.6} {:.6} {:.6}\n",
                triple[0], triple[1], triple[2]
            ));
        }
        text
    }

    /// The colour a linear input becomes, for a 3D table.
    ///
    /// Trilinear interpolation between the eight neighbouring cells, which is what
    /// every LUT host does: a nearest-neighbour lookup would band a gradient at
    /// the cell boundaries, and a 17-point cube's cells are visible.
    pub fn sample(&self, red: f32, green: f32, blue: f32) -> [f32; 3] {
        match self {
            Self::Ramp1d { size, values } => {
                let ramp = |channel: usize, input: f32| -> f32 {
                    let position = input.clamp(0.0, 1.0) * (size - 1) as f32;
                    let low = position.floor() as usize;
                    let high = (low + 1).min(size - 1);
                    let t = position - low as f32;
                    let a = values[low * 3 + channel];
                    let b = values[high * 3 + channel];
                    a + (b - a) * t
                };
                [ramp(0, red), ramp(1, green), ramp(2, blue)]
            }
            Self::Cube3d { size, values } => {
                let size = *size;
                let last = size - 1;
                let position = |value: f32| -> (usize, usize, f32) {
                    let scaled = value.clamp(0.0, 1.0) * last as f32;
                    let low = scaled.floor() as usize;
                    let high = (low + 1).min(last);
                    (low, high, scaled - low as f32)
                };
                let (r0, r1, rt) = position(red);
                let (g0, g1, gt) = position(green);
                let (b0, b1, bt) = position(blue);
                let index = |r: usize, g: usize, b: usize| -> [f32; 3] {
                    let base = ((b * size + g) * size + r) * 3;
                    [values[base], values[base + 1], values[base + 2]]
                };
                let lerp = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
                    [
                        a[0] + (b[0] - a[0]) * t,
                        a[1] + (b[1] - a[1]) * t,
                        a[2] + (b[2] - a[2]) * t,
                    ]
                };
                let c00 = lerp(index(r0, g0, b0), index(r1, g0, b0), rt);
                let c10 = lerp(index(r0, g1, b0), index(r1, g1, b0), rt);
                let c01 = lerp(index(r0, g0, b1), index(r1, g0, b1), rt);
                let c11 = lerp(index(r0, g1, b1), index(r1, g1, b1), rt);
                let c0 = lerp(c00, c10, gt);
                let c1 = lerp(c01, c11, gt);
                lerp(c0, c1, bt)
            }
        }
    }
}

fn parse_size(value: Option<&str>) -> Result<usize, LutError> {
    value
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|size| *size >= MIN_LUT_SIZE)
        .ok_or(LutError::SizeOutOfRange)
}

fn parse_value(value: Option<&str>) -> Result<f32, LutError> {
    let value = value
        .and_then(|value| value.parse::<f32>().ok())
        .ok_or(LutError::BadValue)?;
    if !(0.0..=1.0).contains(&value) {
        return Err(LutError::BadValue);
    }
    Ok(value)
}

/// A `DOMAIN_MIN`/`DOMAIN_MAX` triple.
///
/// These are not table values: an HDR table legitimately declares a range above
/// 1, so the numbers are only required to be finite. Whether this build can apply
/// that range is the domain check's decision, and it says so in its own words.
fn parse_domain_triple<'a>(mut parts: impl Iterator<Item = &'a str>) -> Result<[f32; 3], LutError> {
    let mut triple = [0.0f32; 3];
    for value in &mut triple {
        let parsed = parts
            .next()
            .and_then(|text| text.parse::<f32>().ok())
            .filter(|parsed| parsed.is_finite())
            .ok_or(LutError::BadDomain)?;
        *value = parsed;
    }
    Ok(triple)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY_2: &str = "TITLE \"identity\"\nLUT_3D_SIZE 2\n\
        0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";

    #[test]
    fn a_cube_round_trips_through_its_own_text() {
        let lut = Lut::parse_cube(IDENTITY_2).expect("parsed");
        assert_eq!(lut.size(), 2);
        assert_eq!(lut.expected_values(), 24);
        let text = lut.to_cube("identity");
        let again = Lut::parse_cube(&text).expect("reparsed");
        assert_eq!(again, lut);
    }

    #[test]
    fn an_identity_cube_leaves_every_corner_where_it_was() {
        let lut = Lut::parse_cube(IDENTITY_2).expect("parsed");
        for (r, g, b) in [
            (0.0, 0.0, 0.0),
            (1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0),
            (1.0, 1.0, 1.0),
            (0.5, 0.5, 0.5),
        ] {
            let out = lut.sample(r, g, b);
            assert!(
                (out[0] - r).abs() < 1e-4 && (out[1] - g).abs() < 1e-4 && (out[2] - b).abs() < 1e-4,
                "({r},{g},{b}) became {out:?}"
            );
        }
    }

    #[test]
    fn a_cube_interpolates_between_its_cells_rather_than_snapping() {
        // Snapping would band a gradient at the cell boundary, which on a 2-point
        // cube is the middle of the picture.
        let lut = Lut::parse_cube(IDENTITY_2).expect("parsed");
        let mid = lut.sample(0.5, 0.0, 0.0);
        assert!((mid[0] - 0.5).abs() < 1e-4, "got {mid:?}");
    }

    #[test]
    fn a_one_dimensional_table_applies_per_channel() {
        let text = "LUT_1D_SIZE 3\n0 0 0\n0.5 0.25 0.75\n1 1 1\n";
        let lut = Lut::parse_cube(text).expect("parsed");
        assert!(!lut.is_3d());
        assert_eq!(lut.size(), 3);
        let out = lut.sample(0.5, 0.5, 0.5);
        assert!((out[0] - 0.5).abs() < 1e-4, "red stayed a line");
        assert!((out[1] - 0.25).abs() < 1e-4, "green follows its own ramp");
        assert!((out[2] - 0.75).abs() < 1e-4, "blue follows its own ramp");
    }

    #[test]
    fn a_header_without_a_size_is_refused() {
        assert_eq!(
            Lut::parse_cube("0 0 0\n1 1 1\n").err(),
            Some(LutError::NoHeader)
        );
    }

    #[test]
    fn both_sizes_at_once_are_ambiguous_rather_than_preferred() {
        let text = "LUT_1D_SIZE 2\nLUT_3D_SIZE 2\n0 0 0\n";
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::AmbiguousKind));
    }

    #[test]
    fn a_value_count_that_disagrees_with_the_size_is_refused() {
        // A half-loaded LUT is a half-graded picture, so the file is refused
        // rather than read as a smaller table.
        let text = "LUT_3D_SIZE 2\n0 0 0\n1 1 1\n";
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::CountMismatch));
    }

    #[test]
    fn a_value_outside_zero_to_one_is_refused() {
        let text = "LUT_1D_SIZE 2\n0 0 0\n2 1 1\n";
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::BadValue));
    }

    #[test]
    fn a_size_this_build_cannot_hold_is_refused_rather_than_truncated() {
        let text = "LUT_3D_SIZE 200\n0 0 0\n";
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::SizeOutOfRange));
    }

    #[test]
    fn a_domain_other_than_zero_to_one_is_refused_rather_than_resampled() {
        let text = "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::BadDomain));
    }

    #[test]
    fn comments_and_title_lines_do_not_become_values() {
        let text = "# a grade\nTITLE \"x\"\nLUT_1D_SIZE 2\n0 0 0 # black\n1 1 1\n";
        // An inline comment after values is not part of the format, so the fourth
        // token makes the line invalid rather than silently ignored.
        assert_eq!(Lut::parse_cube(text).err(), Some(LutError::BadValue));
        let text = "# a grade\nTITLE \"x\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n";
        assert!(Lut::parse_cube(text).is_ok());
    }
}
